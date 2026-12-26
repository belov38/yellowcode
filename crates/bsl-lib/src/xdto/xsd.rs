use super::lexical::XS_NS;
use super::model::*;
use super::xdto_file::{Budget, apply_facet, dedupe, is_facet, parse_bool, unique_anon};
use super::{Fault, Scope, XdtoParseError, XmlElement, perr};

const MAX_NESTING: usize = 32;

struct Ctx {
    anon: std::collections::HashSet<String>,
    pkg: Package,
    el_q: bool,
    at_q: bool,
    budget: Budget,
    refs: Vec<(Option<usize>, usize, QName)>,
}

fn property_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect()
}

const MAX_NAMES_TOTAL: usize = 2_000_000;

#[derive(Default)]
struct Names(std::collections::HashMap<String, usize>);

impl Names {
    fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    fn add(&mut self, name: String) {
        *self.0.entry(name).or_default() += 1;
    }

    fn drop_one(&mut self, name: &str) {
        if let Some(n) = self.0.get_mut(name) {
            *n -= 1;
            if *n == 0 {
                self.0.remove(name);
            }
        }
    }
}

#[derive(Default)]
struct Added {
    names: Vec<String>,
    elements: Vec<String>,
}

#[derive(Default)]
struct Naming {
    names: Names,
    elements: Names,
    work: usize,
}

impl Naming {
    fn spend(&mut self) -> Result<(), XdtoParseError> {
        self.work += 1;
        if self.work > MAX_NAMES_TOTAL {
            return perr("XSD: too many properties with those of the base types");
        }
        Ok(())
    }

    fn leave(&mut self, added: &Added) {
        for n in &added.names {
            self.names.drop_one(n);
        }
        for n in &added.elements {
            self.elements.drop_one(n);
        }
    }

    fn walk(
        &mut self,
        types: &mut [TypeDef],
        children: &[Vec<usize>],
        rank: &[usize],
        roots: Vec<usize>,
        seen: &mut [bool],
        first: &mut Option<(usize, XdtoParseError)>,
    ) {
        enum Step {
            Enter(usize),
            Leave(Added),
        }
        let mut stack: Vec<Step> = roots.into_iter().rev().map(Step::Enter).collect();
        while let Some(step) = stack.pop() {
            let i = match step {
                Step::Leave(added) => {
                    self.leave(&added);
                    continue;
                }
                Step::Enter(i) => i,
            };
            if seen.get(i).copied() != Some(false) {
                continue;
            }
            if let Some(s) = seen.get_mut(i) {
                *s = true;
            }
            let Some(TypeDef::Object(o)) = types.get_mut(i) else {
                continue;
            };
            let mut added = Added::default();
            let named = self.name_type(o, &mut added);
            stack.push(Step::Leave(added));
            match named {
                Ok(()) => stack.extend(
                    children
                        .get(i)
                        .into_iter()
                        .flatten()
                        .rev()
                        .map(|c| Step::Enter(*c)),
                ),
                Err(e) => {
                    let r = rank.get(i).copied().unwrap_or(usize::MAX);
                    if first.as_ref().is_none_or(|(at, _)| r < *at) {
                        *first = Some((r, e));
                    }
                }
            }
        }
    }

    fn name_type(&mut self, o: &mut ObjectType, added: &mut Added) -> Result<(), XdtoParseError> {
        let mut elements = std::collections::HashSet::new();
        let mut attributes = std::collections::HashSet::new();
        for p in &mut o.properties {
            if p.form == Form::Text {
                continue;
            }
            self.spend()?;
            let xml = std::mem::take(&mut p.name);
            let plain = property_name(&xml);
            let fault = |fault: Fault| {
                Err(XdtoParseError {
                    message: format!("XSD: the property {plain} of {}", o.name.clark()),
                    fault: Some(fault),
                })
            };
            let own = if p.form == Form::Element {
                &mut elements
            } else {
                &mut attributes
            };
            if !own.insert(plain.to_lowercase()) {
                if p.form != Form::Element {
                    return perr(format!(
                        "XSD: two attributes of {} make the property {plain}",
                        o.name.clark()
                    ));
                }
                return fault(Fault::DuplicateProperty {
                    ty: o.name.clone(),
                    name: plain.clone(),
                });
            }
            let mut name = plain.clone();
            let mut n = 0u32;
            while self.names.has(&name.to_lowercase()) {
                self.spend()?;
                n += 1;
                name = format!("{plain}{n}");
            }
            if p.form == Form::Element && self.elements.has(&xml) {
                return fault(Fault::InheritedProperty {
                    ty: o.name.clone(),
                    name,
                });
            }
            let folded = name.to_lowercase();
            self.names.add(folded.clone());
            added.names.push(folded);
            if p.form == Form::Element {
                added.elements.push(xml.clone());
            }
            p.local_name = (name != xml).then_some(xml);
            p.name = name;
        }
        for n in &added.elements {
            self.elements.add(n.clone());
        }
        Ok(())
    }
}

type Imported<'a> = std::collections::HashMap<(&'a str, &'a str), &'a ObjectType>;

fn name_properties(pkg: &mut Package, imported: &[&Package]) -> Result<(), XdtoParseError> {
    let count = pkg.types.len();
    let index: std::collections::HashMap<&str, usize> = pkg
        .types
        .iter()
        .enumerate()
        .map(|(i, t)| (t.name().name.as_str(), i))
        .collect();
    let mut bases: Vec<Option<usize>> = vec![None; count];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut roots = Vec::new();
    let mut outer: std::collections::BTreeMap<(String, String), Vec<usize>> = Default::default();
    for (i, t) in pkg.types.iter().enumerate() {
        let TypeDef::Object(o) = t else { continue };
        match &o.base {
            Some(b) if b.ns != pkg.ns => outer
                .entry((b.ns.clone(), b.name.clone()))
                .or_default()
                .push(i),
            Some(b) => match index.get(b.name.as_str()) {
                Some(&at) if matches!(pkg.types.get(at), Some(TypeDef::Object(_))) => {
                    if let Some(slot) = bases.get_mut(i) {
                        *slot = Some(at);
                    }
                    if let Some(c) = children.get_mut(at) {
                        c.push(i);
                    }
                }
                _ => roots.push(i),
            },
            None => roots.push(i),
        }
    }
    let (rank, order) = declared_order(&bases);
    let mut seen = vec![false; count];
    let mut first = None;
    let mut naming = Naming::default();
    naming.walk(
        &mut pkg.types,
        &children,
        &rank,
        roots,
        &mut seen,
        &mut first,
    );
    let mut known: Imported<'_> = Default::default();
    for t in imported.iter().flat_map(|p| &p.types) {
        if let TypeDef::Object(o) = t {
            known.entry((&o.name.ns, &o.name.name)).or_insert(o);
        }
    }
    for ((ns, name), derived) in outer {
        let added = enter_imported(&mut naming, &known, &ns, &name)?;
        naming.walk(
            &mut pkg.types,
            &children,
            &rank,
            derived,
            &mut seen,
            &mut first,
        );
        naming.leave(&added);
    }
    for i in order {
        naming.walk(
            &mut pkg.types,
            &children,
            &rank,
            vec![i],
            &mut seen,
            &mut first,
        );
    }
    match first {
        Some((_, e)) => Err(e),
        None => Ok(()),
    }
}

fn declared_order(bases: &[Option<usize>]) -> (Vec<usize>, Vec<usize>) {
    let mut rank = vec![usize::MAX; bases.len()];
    let mut order = Vec::with_capacity(bases.len());
    let mut met = vec![false; bases.len()];
    for start in 0..bases.len() {
        let mut chain = Vec::new();
        let mut at = Some(start);
        while let Some(i) = at
            && let Some(m) = met.get_mut(i)
            && !*m
        {
            *m = true;
            chain.push(i);
            at = bases.get(i).copied().flatten();
        }
        for i in chain.into_iter().rev() {
            if let Some(r) = rank.get_mut(i) {
                *r = order.len();
            }
            order.push(i);
        }
    }
    (rank, order)
}

fn enter_imported(
    naming: &mut Naming,
    known: &Imported<'_>,
    ns: &str,
    name: &str,
) -> Result<Added, XdtoParseError> {
    let mut added = Added::default();
    let mut met = std::collections::HashSet::new();
    let mut at = known.get(&(ns, name)).copied();
    while let Some(o) = at
        && met.insert((&o.name.ns, &o.name.name))
    {
        for p in &o.properties {
            naming.spend()?;
            let folded = p.name.to_lowercase();
            naming.names.add(folded.clone());
            added.names.push(folded);
            if p.form == Form::Element {
                let xml = p.local_name.as_deref().unwrap_or(&p.name).to_string();
                naming.elements.add(xml.clone());
                added.elements.push(xml);
            }
        }
        at = o
            .base
            .as_ref()
            .and_then(|b| known.get(&(b.ns.as_str(), b.name.as_str())))
            .copied();
    }
    Ok(added)
}

fn check_attrs(e: &XmlElement, allowed: &[&str]) -> Result<(), XdtoParseError> {
    for a in &e.attrs {
        if a.qname == "xmlns" || a.prefix == "xmlns" {
            continue;
        }
        if !a.ns.is_empty() {
            continue;
        }
        if !allowed.contains(&a.local.as_str()) {
            return perr(format!(
                "XSD: attribute `{}` of <{}> is not supported",
                a.local, e.local
            ));
        }
    }
    Ok(())
}

fn unsupported<T>(e: &XmlElement, within: &str) -> Result<T, XdtoParseError> {
    perr(format!("XSD: <{}> in <{within}> is not supported", e.local))
}

fn in_xs(e: &XmlElement, within: &str) -> Result<(), XdtoParseError> {
    if e.ns == XS_NS {
        Ok(())
    } else {
        perr(format!(
            "XSD: element <{}> of namespace `{}` in <{within}> is not supported",
            e.local, e.ns
        ))
    }
}

fn qattr(e: &XmlElement, attr: &str, scope: &Scope) -> Result<Option<QName>, XdtoParseError> {
    e.attr(attr)
        .map(|v| scope.qname(v, &format!("<{}> {attr}", e.local)))
        .transpose()
}

fn form_default(e: &XmlElement, attr: &str) -> Result<bool, XdtoParseError> {
    match e.attr(attr).map(str::trim) {
        None | Some("unqualified") => Ok(false),
        Some("qualified") => Ok(true),
        Some(o) => perr(format!("XSD: {attr}=`{o}` is not supported")),
    }
}

pub fn parse_xsd(root: &XmlElement) -> Result<Package, XdtoParseError> {
    parse_xsd_with(root, &[])
}

pub fn parse_xsd_with(root: &XmlElement, imported: &[&Package]) -> Result<Package, XdtoParseError> {
    if root.ns != XS_NS || root.local != "schema" {
        return perr(format!(
            "XSD: the root is <{}> of `{}`, expected <schema>",
            root.local, root.ns
        ));
    }
    check_attrs(
        root,
        &[
            "targetNamespace",
            "elementFormDefault",
            "attributeFormDefault",
            "version",
            "id",
        ],
    )?;
    let mut ctx = Ctx {
        anon: Default::default(),
        pkg: Package {
            ns: root.attr("targetNamespace").unwrap_or("").to_string(),
            from_schema: true,
            ..Package::default()
        },
        el_q: form_default(root, "elementFormDefault")?,
        at_q: form_default(root, "attributeFormDefault")?,
        budget: Budget::default(),
        refs: Vec::new(),
    };
    ctx.pkg.element_qualified = ctx.el_q;
    ctx.pkg.attribute_qualified = ctx.at_q;
    let mut scope = Scope::default();
    scope.push(root);
    for c in root.elements() {
        in_xs(c, "schema")?;
        scope.push(c);
        let r = match c.local.as_str() {
            "annotation" => Ok(()),
            "import" => check_attrs(c, &["namespace", "schemaLocation", "id"]),
            "simpleType" => {
                check_attrs(c, &["name", "id", "final"])?;
                let Some(name) = c.attr("name") else {
                    return perr("XSD: a global <simpleType> without name");
                };
                let vt = simple_type(c, name, &mut scope, &mut ctx, 0)?;
                ctx.pkg.types.push(TypeDef::Value(vt));
                Ok(())
            }
            "complexType" => {
                let Some(name) = c.attr("name") else {
                    return perr("XSD: a global <complexType> without name");
                };
                let ot = complex_type(c, name, &mut scope, &mut ctx, 0)?;
                ctx.pkg.types.push(TypeDef::Object(ot));
                Ok(())
            }
            "element" => global_element(c, &mut scope, &mut ctx),
            _ => unsupported(c, "schema"),
        };
        scope.pop();
        r?;
    }
    scope.pop();
    let refs = std::mem::take(&mut ctx.refs);
    for (prop, ty, target) in refs {
        let found = if target.ns == ctx.pkg.ns {
            ctx.pkg
                .globals
                .iter()
                .find(|g| g.name == target.name)
                .cloned()
        } else {
            imported
                .iter()
                .find(|p| p.ns == target.ns)
                .and_then(|p| p.globals.iter().find(|g| g.name == target.name))
                .cloned()
        };
        let Some(g) = found else {
            return perr(format!(
                "XSD: the element reference {} does not name a global element of this schema or of an imported one",
                target.clark()
            ));
        };
        if let Some(TypeDef::Object(o)) = ctx.pkg.types.get_mut(ty)
            && let Some(p) = prop.and_then(|i| o.properties.get_mut(i))
        {
            p.ty = g.ty;
            p.nillable |= g.nillable;
        }
    }
    name_properties(&mut ctx.pkg, imported)?;
    Ok(ctx.pkg)
}

fn global_element(e: &XmlElement, scope: &mut Scope, ctx: &mut Ctx) -> Result<(), XdtoParseError> {
    check_attrs(e, &["name", "type", "nillable", "id", "default", "fixed"])?;
    let Some(name) = e.attr("name") else {
        return perr("XSD: a global <element> without name");
    };
    let mut p = element_property(e, name, scope, ctx, "", 0)?;
    p.lower = 1;
    p.upper = 1;
    p.qualified = true;
    ctx.pkg.globals.push(p);
    Ok(())
}

fn simple_type(
    e: &XmlElement,
    name: &str,
    scope: &mut Scope,
    ctx: &mut Ctx,
    depth: usize,
) -> Result<ValueType, XdtoParseError> {
    if depth > MAX_NESTING {
        return perr("XSD: simple type nesting is too deep");
    }
    let mut def: Option<ValueType> = None;
    for c in e.elements() {
        in_xs(c, "simpleType")?;
        scope.push(c);
        let r = match c.local.as_str() {
            "annotation" => Ok(()),
            "restriction" | "list" | "union" if def.is_some() => {
                perr(format!("XSD: simpleType {name} has two derivations"))
            }
            "restriction" => {
                def = Some(restriction(c, name, scope, ctx, depth)?);
                Ok(())
            }
            "list" => {
                def = Some(list(c, name, scope, ctx, depth)?);
                Ok(())
            }
            "union" => {
                def = Some(union(c, name, scope, ctx, depth)?);
                Ok(())
            }
            _ => unsupported(c, "simpleType"),
        };
        scope.pop();
        r?;
    }
    def.map_or_else(
        || perr(format!("XSD: simpleType {name} has no derivation")),
        Ok,
    )
}

fn anon_simple(
    c: &XmlElement,
    name: &str,
    scope: &mut Scope,
    ctx: &mut Ctx,
    depth: usize,
) -> Result<QName, XdtoParseError> {
    check_attrs(c, &["id"])?;
    let vt = simple_type(c, name, scope, ctx, depth + 1)?;
    let q = vt.name.clone();
    ctx.pkg.anonymous_types.push(ctx.pkg.types.len());
    ctx.pkg.types.push(TypeDef::Value(vt));
    Ok(q)
}

fn restriction(
    e: &XmlElement,
    name: &str,
    scope: &mut Scope,
    ctx: &mut Ctx,
    depth: usize,
) -> Result<ValueType, XdtoParseError> {
    check_attrs(e, &["base", "id"])?;
    let mut base = qattr(e, "base", scope)?;
    let mut facets = Facets::default();
    for c in e.elements() {
        in_xs(c, "restriction")?;
        scope.push(c);
        let r = if c.local == "annotation" {
            Ok(())
        } else if c.local == "simpleType" {
            if base.is_some() {
                perr(format!(
                    "XSD: simpleType {name}: base and a nested simpleType"
                ))
            } else {
                anon_simple(c, &format!("{name}#base"), scope, ctx, depth).map(|q| base = Some(q))
            }
        } else if is_facet(&c.local) {
            check_attrs(c, &["value", "fixed", "id"]).and_then(|()| {
                let Some(v) = c.attr("value") else {
                    return perr(format!("XSD: facet {} without value", c.local));
                };
                if let Some(f) = c.attr("fixed") {
                    parse_bool("fixed", f)?;
                }
                let v = if c.local == "pattern" || c.local == "enumeration" {
                    v
                } else {
                    v.trim()
                };
                apply_facet(&mut facets, &c.local, v, &mut ctx.budget).map_err(|mut e| {
                    if let Some(Fault::Pattern { ty, .. }) = &mut e.fault {
                        *ty = QName::new(&ctx.pkg.ns, name);
                    }
                    e
                })
            })
        } else {
            unsupported(c, "restriction")
        };
        scope.pop();
        r?;
    }
    if base.is_none() {
        return perr(format!("XSD: restriction in {name} has no base"));
    }
    Ok(ValueType {
        name: QName::new(&ctx.pkg.ns, name),
        base,
        variety: Variety::Atomic,
        facets,
    })
}

fn list(
    e: &XmlElement,
    name: &str,
    scope: &mut Scope,
    ctx: &mut Ctx,
    depth: usize,
) -> Result<ValueType, XdtoParseError> {
    check_attrs(e, &["itemType", "id"])?;
    let mut item = qattr(e, "itemType", scope)?;
    for c in e.elements() {
        in_xs(c, "list")?;
        scope.push(c);
        let r = match c.local.as_str() {
            "annotation" => Ok(()),
            "simpleType" if item.is_none() => {
                anon_simple(c, &format!("{name}#item"), scope, ctx, depth).map(|q| item = Some(q))
            }
            _ => unsupported(c, "list"),
        };
        scope.pop();
        r?;
    }
    let Some(item) = item else {
        return perr(format!("XSD: list {name} has no item type"));
    };
    Ok(ValueType {
        name: QName::new(&ctx.pkg.ns, name),
        base: None,
        variety: Variety::List { item },
        facets: Facets::default(),
    })
}

fn union(
    e: &XmlElement,
    name: &str,
    scope: &mut Scope,
    ctx: &mut Ctx,
    depth: usize,
) -> Result<ValueType, XdtoParseError> {
    check_attrs(e, &["memberTypes", "id"])?;
    let mut members = Vec::new();
    if let Some(v) = e.attr("memberTypes") {
        for part in v.split_whitespace() {
            members.push(scope.qname(part, "memberTypes")?);
        }
    }
    let mut n = 0;
    for c in e.elements() {
        in_xs(c, "union")?;
        scope.push(c);
        let r = match c.local.as_str() {
            "annotation" => Ok(()),
            "simpleType" => {
                n += 1;
                anon_simple(c, &format!("{name}#{n}"), scope, ctx, depth).map(|q| members.push(q))
            }
            _ => unsupported(c, "union"),
        };
        scope.pop();
        r?;
    }
    let members = dedupe(members);
    if members.is_empty() {
        return perr(format!("XSD: union {name} has no member types"));
    }
    Ok(ValueType {
        name: QName::new(&ctx.pkg.ns, name),
        base: None,
        variety: Variety::Union { members },
        facets: Facets::default(),
    })
}

fn occurs(e: &XmlElement, attr: &str, default: i64) -> Result<i64, XdtoParseError> {
    match e.attr(attr).map(str::trim) {
        None => Ok(default),
        Some("unbounded") if attr == "maxOccurs" => Ok(-1),
        Some(v) => v
            .parse::<u32>()
            .map(i64::from)
            .or_else(|_| perr(format!("XSD: {attr}=`{v}` is not valid"))),
    }
}

fn element_property(
    e: &XmlElement,
    name: &str,
    scope: &mut Scope,
    ctx: &mut Ctx,
    owner: &str,
    depth: usize,
) -> Result<Property, XdtoParseError> {
    let mut ty = qattr(e, "type", scope)?;
    let mut inline = 0;
    for c in e.elements() {
        in_xs(c, "element")?;
        match c.local.as_str() {
            "annotation" => {}
            "simpleType" | "complexType" => {
                inline += 1;
                if inline > 1 || ty.is_some() {
                    return perr(format!("XSD: element {name} has more than one type"));
                }
                scope.push(c);
                let an = unique_anon(&mut ctx.anon, format!("{owner}#{name}"));
                let def = if c.local == "simpleType" {
                    check_attrs(c, &["id"])?;
                    TypeDef::Value(simple_type(c, &an, scope, ctx, depth + 1)?)
                } else {
                    TypeDef::Object(complex_type(c, &an, scope, ctx, depth + 1)?)
                };
                scope.pop();
                ty = Some(def.name().clone());
                ctx.pkg.anonymous_types.push(ctx.pkg.types.len());
                ctx.pkg.types.push(def);
            }
            _ => return unsupported(c, "element"),
        }
    }
    let lower = occurs(e, "minOccurs", 1)?;
    let upper = occurs(e, "maxOccurs", 1)?;
    if upper != -1 && upper < lower {
        return perr(format!(
            "XSD: element {name}: maxOccurs is less than minOccurs"
        ));
    }
    let qualified = match e.attr("form").map(str::trim) {
        None => ctx.el_q,
        Some("qualified") => true,
        Some("unqualified") => false,
        Some(o) => return perr(format!("XSD: element {name}: form=`{o}` is not supported")),
    };
    Ok(Property {
        name: name.to_string(),
        ty: ty.unwrap_or_else(|| QName::new(XS_NS, "anyType")),
        lower: lower as u32,
        upper,
        nillable: match e.attr("nillable") {
            Some(v) => parse_bool("nillable", v)?,
            None => false,
        },
        form: Form::Element,
        qualified,
        default: e.attr("default").or(e.attr("fixed")).map(str::to_string),
        local_name: None,
        fixed: e.attr("fixed").map(str::to_string),
    })
}

fn attribute_property(
    e: &XmlElement,
    scope: &mut Scope,
    ctx: &mut Ctx,
    owner: &str,
    depth: usize,
) -> Result<Property, XdtoParseError> {
    check_attrs(
        e,
        &["name", "type", "use", "default", "fixed", "form", "id"],
    )?;
    let Some(name) = e.attr("name") else {
        return perr(format!(
            "XSD: <attribute> in {owner} without name (ref is not supported)"
        ));
    };
    let mut ty = qattr(e, "type", scope)?;
    for c in e.elements() {
        in_xs(c, "attribute")?;
        match c.local.as_str() {
            "annotation" => {}
            "simpleType" if ty.is_none() => {
                scope.push(c);
                let q = {
                    let an = unique_anon(&mut ctx.anon, format!("{owner}#{name}"));
                    anon_simple(c, &an, scope, ctx, depth)
                };
                scope.pop();
                ty = Some(q?);
            }
            _ => return unsupported(c, "attribute"),
        }
    }
    let lower = match e.attr("use").map(str::trim) {
        None | Some("optional") => 0,
        Some("required") => 1,
        Some(o) => return perr(format!("XSD: attribute {name}: use=`{o}` is not supported")),
    };
    let qualified = match e.attr("form").map(str::trim) {
        None => ctx.at_q,
        Some("qualified") => true,
        Some("unqualified") => false,
        Some(o) => {
            return perr(format!(
                "XSD: attribute {name}: form=`{o}` is not supported"
            ));
        }
    };
    Ok(Property {
        name: name.to_string(),
        ty: ty.unwrap_or_else(|| QName::new(XS_NS, "anySimpleType")),
        lower,
        upper: 1,
        nillable: false,
        form: Form::Attribute,
        qualified,
        default: e.attr("default").or(e.attr("fixed")).map(str::to_string),
        local_name: None,
        fixed: e.attr("fixed").map(str::to_string),
    })
}

fn complex_type(
    e: &XmlElement,
    name: &str,
    scope: &mut Scope,
    ctx: &mut Ctx,
    depth: usize,
) -> Result<ObjectType, XdtoParseError> {
    if depth > MAX_NESTING {
        return perr("XSD: complex type nesting is too deep");
    }
    check_attrs(e, &["name", "abstract", "mixed", "id"])?;
    let mut base = None;
    let mut props: Vec<Property> = Vec::new();
    let mut refs: Vec<(usize, QName)> = Vec::new();
    let mut seen_content = false;
    let mut mixed: Option<bool> = None;
    for c in e.elements() {
        in_xs(c, "complexType")?;
        scope.push(c);
        let r: Result<(), XdtoParseError> = (|| {
            match c.local.as_str() {
                "annotation" => {}
                "sequence" | "choice" | "all" => {
                    if seen_content {
                        return perr(format!("XSD: complexType {name} has two content models"));
                    }
                    seen_content = true;
                    group(c, name, scope, ctx, depth, &mut props, &mut refs)?;
                }
                "attribute" => {
                    let p = attribute_property(c, scope, ctx, name, depth)?;
                    props.push(p);
                }
                "simpleContent" | "complexContent" => {
                    if seen_content {
                        return perr(format!("XSD: complexType {name} has two content models"));
                    }
                    seen_content = true;
                    content(
                        c, name, scope, ctx, depth, &mut base, &mut mixed, &mut props, &mut refs,
                    )?;
                }
                _ => return unsupported(c, "complexType"),
            }
            Ok(())
        })();
        scope.pop();
        r?;
    }
    finish_object(e, name, base, mixed, props, refs, ctx)
}

fn finish_object(
    e: &XmlElement,
    name: &str,
    base: Option<QName>,
    content_mixed: Option<bool>,
    props: Vec<Property>,
    refs: Vec<(usize, QName)>,
    ctx: &mut Ctx,
) -> Result<ObjectType, XdtoParseError> {
    let mut order: Vec<usize> = (0..props.len()).collect();
    order.sort_by_key(|&i| usize::from(props[i].form != Form::Attribute));
    let mut remap = vec![0usize; props.len()];
    for (new, &old) in order.iter().enumerate() {
        remap[old] = new;
    }
    let mut slots: Vec<Option<Property>> = props.into_iter().map(Some).collect();
    let properties: Vec<Property> = order.iter().filter_map(|&i| slots[i].take()).collect();
    let ty_index = ctx.pkg.types.len();
    for (old, target) in refs {
        ctx.refs.push((Some(remap[old]), ty_index, target));
    }
    let flag = |a: &str| e.attr(a).map(|v| parse_bool(a, v)).transpose();
    Ok(ObjectType {
        name: QName::new(&ctx.pkg.ns, name),
        base,
        open: false,
        abstract_: flag("abstract")?.unwrap_or(false),
        mixed: content_mixed.map_or_else(|| flag("mixed").map(|f| f.unwrap_or(false)), Ok)?,
        sequenced: false,
        ordered: !unordered_content(e),
        properties,
    })
}

fn group(
    g: &XmlElement,
    owner: &str,
    scope: &mut Scope,
    ctx: &mut Ctx,
    depth: usize,
    props: &mut Vec<Property>,
    refs: &mut Vec<(usize, QName)>,
) -> Result<(), XdtoParseError> {
    check_attrs(g, &["minOccurs", "maxOccurs", "id"])?;
    if occurs(g, "minOccurs", 1)? != 1 || occurs(g, "maxOccurs", 1)? != 1 {
        return perr(format!(
            "XSD: <{}> with minOccurs/maxOccurs other than 1 in {owner} is not supported",
            g.local
        ));
    }
    let choice = g.local == "choice";
    for c in g.elements() {
        in_xs(c, &g.local)?;
        scope.push(c);
        let r: Result<(), XdtoParseError> = (|| {
            match c.local.as_str() {
                "annotation" => {}
                "element" => {
                    check_attrs(
                        c,
                        &[
                            "name",
                            "type",
                            "ref",
                            "minOccurs",
                            "maxOccurs",
                            "nillable",
                            "form",
                            "default",
                            "fixed",
                            "id",
                        ],
                    )?;
                    let target = qattr(c, "ref", scope)?;
                    if target.is_some() && (c.attr("name").is_some() || c.attr("type").is_some()) {
                        return perr(format!(
                            "XSD: <element> in {owner} has `ref` together with `name` or `type`"
                        ));
                    }
                    let mut p = match &target {
                        Some(t) => {
                            let mut p = element_property(c, &t.name, scope, ctx, owner, depth)?;
                            p.qualified = true;
                            refs.push((props.len(), t.clone()));
                            p
                        }
                        None => {
                            let Some(n) = c.attr("name") else {
                                return perr(format!("XSD: <element> in {owner} has no name"));
                            };
                            element_property(c, n, scope, ctx, owner, depth)?
                        }
                    };
                    if choice {
                        p.lower = 0;
                    }
                    props.push(p);
                }
                _ => return unsupported(c, &g.local),
            }
            Ok(())
        })();
        scope.pop();
        r?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn content(
    c: &XmlElement,
    owner: &str,
    scope: &mut Scope,
    ctx: &mut Ctx,
    depth: usize,
    base: &mut Option<QName>,
    mixed: &mut Option<bool>,
    props: &mut Vec<Property>,
    refs: &mut Vec<(usize, QName)>,
) -> Result<(), XdtoParseError> {
    let simple = c.local == "simpleContent";
    check_attrs(c, if simple { &["id"] } else { &["id", "mixed"] })?;
    if let Some(v) = c.attr("mixed") {
        *mixed = Some(parse_bool("mixed", v)?);
    }
    for d in c.elements() {
        in_xs(d, &c.local)?;
        scope.push(d);
        let r: Result<(), XdtoParseError> = (|| {
            match d.local.as_str() {
                "annotation" => {}
                "extension" => {
                    check_attrs(d, &["base", "id"])?;
                    let Some(b) = qattr(d, "base", scope)? else {
                        return perr(format!("XSD: extension in {owner} has no base"));
                    };
                    for x in d.elements() {
                        in_xs(x, "extension")?;
                        scope.push(x);
                        let r: Result<(), XdtoParseError> = (|| {
                            match x.local.as_str() {
                                "annotation" => {}
                                "attribute" => {
                                    props.push(attribute_property(x, scope, ctx, owner, depth)?)
                                }
                                "sequence" | "choice" | "all" if !simple => {
                                    group(x, owner, scope, ctx, depth, props, refs)?
                                }
                                _ => return unsupported(x, "extension"),
                            }
                            Ok(())
                        })();
                        scope.pop();
                        r?;
                    }
                    if simple {
                        props.push(Property {
                            name: "__content".into(),
                            ty: b,
                            lower: 1,
                            upper: 1,
                            nillable: false,
                            form: Form::Text,
                            qualified: false,
                            default: None,
                            local_name: None,
                            fixed: None,
                        });
                    } else {
                        *base = Some(b);
                    }
                }
                _ => return unsupported(d, &c.local),
            }
            Ok(())
        })();
        scope.pop();
        r?;
    }
    Ok(())
}

fn unordered_content(e: &XmlElement) -> bool {
    let is = |x: &XmlElement| x.ns == XS_NS && matches!(x.local.as_str(), "all" | "choice");
    e.elements().any(|c| {
        is(c)
            || (c.ns == XS_NS
                && c.local == "complexContent"
                && c.elements().any(|x| x.elements().any(is)))
    })
}
