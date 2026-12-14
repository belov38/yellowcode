use super::*;
use mdconf::{EntryMeta, EntrySource, Inflated, ObjectFilter, Stages};
use memory_budget::{BudgetedVec, Category, Limits as MemoryLimits, MemoryBudget};
use std::sync::Arc;
use v8users::Uuid16;

pub(super) struct Facts {
    pub roles: Vec<RoleChoice>,
    pub admin: Vec<brace::Guid>,
    pub separated: bool,
    pub user_separators: Vec<String>,
}

const ADMINISTRATION_RIGHT_GUID: &str = "900e3c92-6e18-4874-846a-b28780b5b54c";
const MAX_CONFIG_ROWS: usize = 500_000;
const MAX_CONFIG_NAME: usize = 4096;
const ENTRY_LIMIT: u64 = 32 * 1_048_576;
const TOTAL_LIMIT: u64 = 128 * 1_048_576;
const DECODED_ENTRY_LIMIT: u64 = 192 * 1_048_576;
const DECODED_TOTAL_LIMIT: u64 = 256 * 1_048_576;
const RIGHTS_LIMIT: u64 = 16 * 1_048_576;
const RIGHTS_MEMORY_LIMIT: u64 = 64 * 1_048_576;
const RIGHTS_TOTAL_LIMIT: u64 = 1024 * 1_048_576;

fn refusal() -> memory_budget::MemoryLimit {
    memory_budget::MemoryLimit {
        category: Category::Metadata,
        requested: 0,
        reason: memory_budget::LimitReason::Category,
    }
}

struct Bounded<'a> {
    source: &'a infobase::config::ConfigTxnSource<'a>,
    inflated: std::cell::Cell<u64>,
    memory: MemoryBudget,
}

impl<'a> Bounded<'a> {
    fn new(source: &'a infobase::config::ConfigTxnSource<'a>) -> Self {
        Self {
            source,
            inflated: std::cell::Cell::new(ENTRY_LIMIT),
            memory: MemoryBudget::new(MemoryLimits::new(TOTAL_LIMIT)),
        }
    }
}

impl EntrySource for Bounded<'_> {
    fn list(&self) -> mdconf::Result<Vec<EntryMeta>> {
        self.source.list()
    }
    fn stored(&self, name: &str) -> mdconf::Result<Option<Vec<u8>>> {
        self.stored_bounded(name, ENTRY_LIMIT as usize)
    }
    fn stored_bounded(&self, name: &str, limit: usize) -> mdconf::Result<Option<Vec<u8>>> {
        self.source
            .stored_bounded(name, limit.min(ENTRY_LIMIT as usize))
    }
    fn stored_inflated_bounded(&self, name: &str, limit: u64) -> mdconf::Result<Option<Inflated>> {
        let limit = limit
            .min(ENTRY_LIMIT)
            .min(TOTAL_LIMIT.saturating_sub(self.inflated.get()));
        let Some(stored_len) = self.source.stored_len(name)? else {
            return Ok(None);
        };
        if stored_len > limit {
            return Err(mdconf::Error::Memory(refusal()));
        }
        let held = self
            .memory
            .try_reserve(Category::Metadata, stored_len)
            .map_err(mdconf::Error::Memory)?;
        let Some(stored) = self.source.stored_bounded(name, stored_len as usize)? else {
            return Ok(None);
        };
        let (bytes, was_deflated) =
            match zraw::inflate_budgeted(&stored, limit, &self.memory, Category::Metadata) {
                Ok(bytes) => (bytes, true),
                Err(
                    zraw::ManagedInflateError::TooLarge(_) | zraw::ManagedInflateError::Memory(_),
                ) => return Err(mdconf::Error::Memory(refusal())),
                Err(_) => {
                    let mut bytes = BudgetedVec::try_with_capacity(
                        &self.memory,
                        Category::Metadata,
                        stored.len(),
                    )
                    .map_err(|_| mdconf::Error::Memory(refusal()))?;
                    bytes
                        .try_extend_from_slice(&stored)
                        .map_err(|_| mdconf::Error::Memory(refusal()))?;
                    (bytes.into_charged_vec(), false)
                }
            };
        self.inflated.set(self.inflated.get() + bytes.len() as u64);
        drop(stored);
        drop(held);
        Ok(Some(Inflated {
            bytes,
            was_deflated,
        }))
    }
}

#[derive(Default)]
struct Decoded(std::sync::atomic::AtomicU64);

impl Decoded {
    fn admit_bytes(&self, bytes: u64) -> std::result::Result<(), mdconf::MeterRefusal> {
        use std::sync::atomic::Ordering;
        let mut current = self.0.load(Ordering::Relaxed);
        loop {
            let total = current
                .checked_add(bytes)
                .filter(|n| *n <= DECODED_TOTAL_LIMIT)
                .ok_or_else(|| mdconf::MeterRefusal(refusal()))?;
            match self
                .0
                .compare_exchange_weak(current, total, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return Ok(()),
                Err(actual) => current = actual,
            }
        }
    }
}

impl mdconf::LoadMeter for Decoded {
    fn admit(&self, _entry: &str, bytes: u64) -> std::result::Result<(), mdconf::MeterRefusal> {
        if bytes > ENTRY_LIMIT {
            return Err(mdconf::MeterRefusal(refusal()));
        }
        Ok(())
    }
    fn hold(&self, _entry: &str, bytes: u64) -> std::result::Result<(), mdconf::MeterRefusal> {
        if bytes > DECODED_ENTRY_LIMIT {
            return Err(mdconf::MeterRefusal(refusal()));
        }
        self.admit_bytes(bytes)
    }
    fn admit_copy(&self, entry: &str, bytes: u64) -> std::result::Result<(), mdconf::MeterRefusal> {
        self.admit(entry, bytes)?;
        self.admit_bytes(bytes)
    }
}

fn invalid_rights() -> UserWriteError {
    UserWriteError::UnsupportedLayout("CONFIG rights unresolved")
}

fn rights_list(node: Option<&brace::Node>) -> Result<&[brace::Node], UserWriteError> {
    node.and_then(brace::Node::as_list)
        .ok_or_else(invalid_rights)
}

fn rights_count(node: Option<&brace::Node>) -> Result<usize, UserWriteError> {
    node.and_then(brace::Node::text)
        .and_then(|t| t.trim().parse::<i64>().ok())
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(invalid_rights)
}

fn counted_exact(nodes: &[brace::Node]) -> Result<&[brace::Node], UserWriteError> {
    let n = rights_count(nodes.first())?;
    let end = n.checked_add(1).ok_or_else(invalid_rights)?;
    if nodes.len() != end {
        return Err(invalid_rights());
    }
    nodes.get(1..end).ok_or_else(invalid_rights)
}

fn bool3(node: Option<&brace::Node>) -> Result<bool, UserWriteError> {
    match node.and_then(brace::Node::text) {
        Some("1") => Ok(true),
        Some("0" | "-1" | "4294967295") => Ok(false),
        _ => Err(invalid_rights()),
    }
}

fn check_unique_guids(guids: &mut BudgetedVec<Uuid16>) -> Result<(), UserWriteError> {
    guids.sort_unstable();
    if guids.windows(2).any(|w| matches!(w, [a, b] if a == b)) {
        return Err(invalid_rights());
    }
    Ok(())
}

fn parse_root_pairs(
    pairs: &[brace::Node],
    admin_right: Uuid16,
    budget: &MemoryBudget,
) -> Result<Option<bool>, UserWriteError> {
    let mut seen = BudgetedVec::try_with_capacity(budget, Category::Metadata, pairs.len() / 2)
        .map_err(|_| invalid_rights())?;
    let mut admin = None;
    for [key, val] in pairs.as_chunks::<2>().0 {
        let id = key
            .text()
            .and_then(Uuid16::parse)
            .ok_or_else(invalid_rights)?;
        let value = bool3(Some(val))?;
        seen.try_push(id).map_err(|_| invalid_rights())?;
        if id == admin_right {
            admin = Some(value);
        }
    }
    check_unique_guids(&mut seen)?;
    Ok(admin)
}

fn parse_root_rightlist(
    rl: &[brace::Node],
    admin_right: Uuid16,
    budget: &MemoryBudget,
) -> Result<Option<bool>, UserWriteError> {
    match rl.first().and_then(brace::Node::text) {
        Some("0") => {
            let tail = rl.get(1..).ok_or_else(invalid_rights)?;
            if !tail.len().is_multiple_of(2) {
                return Err(invalid_rights());
            }
            parse_root_pairs(tail, admin_right, budget)
        }
        Some("1") => {
            let n = rights_count(rl.get(1))?;
            let end = n
                .checked_mul(2)
                .and_then(|x| x.checked_add(2))
                .ok_or_else(invalid_rights)?;
            let pairs = rl.get(2..end).ok_or_else(invalid_rights)?;
            let admin = parse_root_pairs(pairs, admin_right, budget)?;
            let rest = rl.get(end..).ok_or_else(invalid_rights)?;
            if !rest.is_empty() {
                let associations = counted_exact(rest)?;
                let mut seen =
                    BudgetedVec::try_with_capacity(budget, Category::Metadata, associations.len())
                        .map_err(|_| invalid_rights())?;
                for item in associations {
                    let item = rights_list(Some(item))?;
                    let id = item
                        .first()
                        .and_then(brace::Node::text)
                        .and_then(Uuid16::parse)
                        .ok_or_else(invalid_rights)?;
                    let _rls = counted_exact(rights_list(item.get(1))?)?;
                    seen.try_push(id).map_err(|_| invalid_rights())?;
                }
                check_unique_guids(&mut seen)?;
            }
            Ok(admin)
        }
        _ => Err(invalid_rights()),
    }
}

fn root_administration(
    tree: &brace::Node,
    cfg_id: Uuid16,
    admin_right: Uuid16,
    budget: &MemoryBudget,
) -> Result<bool, UserWriteError> {
    let root = rights_list(Some(tree))?;
    let objects = counted_exact(rights_list(root.get(1))?)?;
    let _templates = counted_exact(rights_list(root.get(2))?)?;
    let set_for_new_objects = bool3(root.get(3))?;
    let _set_for_attributes_by_default = bool3(root.get(4))?;
    let _independent_rights_of_child_objects = bool3(root.get(5))?;
    let mut saw_root = false;
    let mut admin = None;
    for object in objects {
        let pair = rights_list(Some(object))?;
        let objref = rights_list(pair.first())?;
        let rightlist = rights_list(pair.get(1))?;
        let id = objref
            .get(1)
            .and_then(brace::Node::text)
            .and_then(Uuid16::parse)
            .ok_or_else(invalid_rights)?;
        let kind = rights_count(objref.get(2))?;
        if id != cfg_id {
            continue;
        }
        if kind == 1 {
            continue;
        }
        if kind != 0 {
            return Err(invalid_rights());
        }
        if saw_root {
            return Err(invalid_rights());
        }
        saw_root = true;
        admin = parse_root_rightlist(rightlist, admin_right, budget)?;
    }
    Ok(admin.unwrap_or(set_for_new_objects))
}

fn role_has_administration(
    source: &infobase::config::ConfigTxnSource<'_>,
    name: &str,
    cfg_id: Uuid16,
    admin_right: Uuid16,
    total_inflated: &mut u64,
) -> Result<bool, UserWriteError> {
    let Some(stored_len) = source.stored_len(name).map_err(|_| invalid_rights())? else {
        return Ok(false);
    };
    let remaining = RIGHTS_TOTAL_LIMIT.saturating_sub(*total_inflated);
    let inflate_limit = RIGHTS_LIMIT.min(remaining);
    if stored_len > inflate_limit {
        return Err(invalid_rights());
    }
    let budget = MemoryBudget::new(MemoryLimits::new(RIGHTS_MEMORY_LIMIT));
    let held = budget
        .try_reserve(Category::Metadata, stored_len)
        .map_err(|_| invalid_rights())?;
    let Some(stored) = source
        .stored_bounded(name, stored_len as usize)
        .map_err(|_| invalid_rights())?
    else {
        return Ok(false);
    };
    let inflated = zraw::inflate_budgeted(&stored, inflate_limit, &budget, Category::Metadata)
        .map_err(|_| invalid_rights())?;
    drop(stored);
    drop(held);
    *total_inflated = total_inflated
        .checked_add(inflated.len() as u64)
        .filter(|n| *n <= RIGHTS_TOTAL_LIMIT)
        .ok_or_else(invalid_rights)?;
    if v8cont::is_container(&inflated) {
        return Err(invalid_rights());
    }
    let body = inflated.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&inflated);
    if body.first() != Some(&b'{') {
        return Err(invalid_rights());
    }
    let tree = brace::parse_bytes_budgeted(&inflated, &budget, Category::Metadata)
        .map_err(|_| invalid_rights())?;
    drop(inflated);
    root_administration(&tree, cfg_id, admin_right, &budget)
}

fn has_separate(object: &mdconf::MdObject, property: &str) -> bool {
    object.props.iter().any(|p| {
        p.name == property && matches!(&p.value, mdconf::Value::Text(v) if v == "Separate")
    })
}

impl Facts {
    pub fn read(tx: &onecd::ReadTxn) -> Result<Self, UserWriteError> {
        let source = infobase::config::ConfigTxnSource::read_bounded(
            tx,
            "CONFIG",
            MAX_CONFIG_ROWS,
            MAX_CONFIG_NAME,
        )
        .map_err(|_| UserWriteError::UnsupportedLayout("CONFIG unavailable"))?;
        if source.is_empty() {
            return Err(UserWriteError::UnsupportedLayout(
                "CONFIG rights unavailable",
            ));
        }
        let cfg = Configuration::load(
            &Bounded::new(&source),
            &LoadOptions {
                keep_source: false,
                profile: LoadProfile::Query,
                extra_stages: Stages::NONE,
                meter: Some(Arc::new(Decoded::default())),
                objects: Some(ObjectFilter {
                    index_kinds: Some(vec![
                        MdKind::Role,
                        MdKind::CommonAttribute,
                        MdKind::Language,
                    ]),
                    keep: Arc::new(|kind, _| {
                        matches!(kind, MdKind::Role | MdKind::CommonAttribute)
                    }),
                }),
                ..Default::default()
            },
        )
        .map_err(|_| UserWriteError::UnsupportedLayout("CONFIG rights or schema unresolved"))?;
        let admin_right = Uuid16::parse(ADMINISTRATION_RIGHT_GUID).ok_or(
            UserWriteError::UnsupportedLayout("Administration schema unavailable"),
        )?;
        let cfg_id = cfg.id;
        let mut raw_roles = Vec::new();
        let mut role_bytes = 0usize;
        for role in cfg.objects.iter().filter(|o| o.kind == MdKind::Role) {
            role_bytes = role_bytes
                .checked_add(role.name.len())
                .filter(|n| *n <= 1_048_576)
                .ok_or(UserWriteError::UnsupportedLayout("role name limit"))?;
            if raw_roles.len() >= 4096 || role.name.len() > 4096 {
                return Err(UserWriteError::UnsupportedLayout("role limit"));
            }
            raw_roles.push((role.id, role.name.clone()));
        }
        let mut separated = false;
        let mut user_separators = Vec::new();
        let mut sep_bytes = 0usize;
        for attr in cfg
            .objects
            .iter()
            .filter(|o| o.kind == MdKind::CommonAttribute)
        {
            if !has_separate(attr, "DataSeparation") {
                continue;
            }
            let users_sep = has_separate(attr, "UsersSeparation");
            let auth_sep = has_separate(attr, "AuthenticationSeparation");
            if users_sep || auth_sep {
                separated = true;
            }
            if users_sep {
                sep_bytes = sep_bytes
                    .checked_add(attr.name.len())
                    .filter(|n| *n <= v8users::MAX_DATA_BYTES)
                    .ok_or(UserWriteError::UnsupportedLayout("separator limit"))?;
                if user_separators.len() >= 4096 {
                    return Err(UserWriteError::UnsupportedLayout("separator limit"));
                }
                user_separators.push(attr.name.clone());
            }
        }
        drop(cfg);

        let mut roles = Vec::with_capacity(raw_roles.len());
        let mut admin = Vec::new();
        let mut total_rights_inflated = 0u64;
        for (id, name) in raw_roles {
            let entry = format!("{id}.0");
            let administrative = role_has_administration(
                &source,
                &entry,
                cfg_id,
                admin_right,
                &mut total_rights_inflated,
            )?;
            if administrative {
                admin.push(id);
            }
            roles.push(RoleChoice {
                id: id.to_string(),
                name,
                administrative,
            });
        }
        Ok(Self {
            roles,
            admin,
            separated,
            user_separators,
        })
    }

    pub fn resolve_roles(&self, cards: &mut [Card]) -> Result<(), Error> {
        let map: BTreeMap<String, &str> = self
            .roles
            .iter()
            .map(|r| (r.id.clone(), r.name.as_str()))
            .collect();
        resolve_roles_from_map(cards, &map, &WRITE_LIMITS)
    }

    pub fn is_admin(&self, c: &Card) -> bool {
        c.data_separation.is_empty()
            && (c.authentication.standard || (c.authentication.os && !c.os_user.trim().is_empty()))
            && c.roles
                .iter()
                .any(|r| brace::Guid::parse(&r.id).is_some_and(|id| self.admin.contains(&id)))
    }

    pub fn roles(&self, roles: &[String]) -> Result<Vec<brace::Guid>, UserWriteError> {
        if roles.len() > 4096 {
            return Err(UserWriteError::InvalidInput("roles limit"));
        }
        let mut result = Vec::with_capacity(roles.len());
        for role in roles {
            let id = brace::Guid::parse(role).ok_or(UserWriteError::InvalidInput("role UUID"))?;
            if result.contains(&id) || !self.roles.iter().any(|r| r.id == id.to_string()) {
                return Err(UserWriteError::InvalidInput("unknown or duplicate role"));
            }
            result.push(id);
        }
        Ok(result)
    }
}
