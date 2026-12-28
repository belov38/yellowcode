use std::fmt::Write as _;

use md_model::forms::Form;
use md_model::xml_origin::XmlPart;
use md_model::{Child, Configuration, EntryData, ExternalObject, MdObject, Module, SubObject};
use sha2::{Digest, Sha256};

#[derive(Default)]
struct Feed {
    hash: Sha256,
    text: String,
}

impl Feed {
    fn bytes(&mut self, part: &[u8]) {
        self.hash.update((part.len() as u64).to_le_bytes());
        self.hash.update(part);
    }

    fn debug(&mut self, value: &dyn std::fmt::Debug) {
        let mut text = std::mem::take(&mut self.text);
        text.clear();
        let _ = write!(text, "{value:?}");
        self.bytes(text.as_bytes());
        self.text = text;
    }

    fn count(&mut self, n: usize) {
        self.hash.update((n as u64).to_le_bytes());
    }

    fn modules<'a>(&mut self, modules: impl IntoIterator<Item = &'a Module>) {
        let modules: Vec<&Module> = modules.into_iter().collect();
        self.count(modules.len());
        for Module { kind, source } in modules {
            self.debug(kind);
            self.bytes(source);
        }
    }

    fn form(&mut self, form: Option<&Form>) {
        let Some(form) = form else {
            self.count(0);
            return;
        };
        self.count(1);
        let Form {
            items,
            attributes,
            commands,
            parameters,
            events,
            source,
            shared: _,
        } = form;
        let Some(source) = source else {
            self.debug(&(items, attributes, commands, parameters, events));
            return;
        };
        match (source.bytes(), source.entry()) {
            (Some(text), _) => self.bytes(text),
            (None, Some(EntryData::Brace(doc))) => self.bytes(&brace::write_doc(doc)),
            (None, other) => self.debug(&other),
        }
    }

    fn subs(&mut self, subs: &[SubObject]) {
        self.count(subs.len());
        for sub in subs {
            let SubObject {
                kind,
                id,
                name,
                props,
                module,
                form,
                template: _,
            } = sub;
            self.debug(&(kind, id, name, props));
            self.modules(module);
            self.form(form.as_ref());
        }
    }

    fn children(&mut self, children: &[Child]) {
        self.count(children.len());
        for child in children {
            let Child {
                tag,
                id,
                name,
                synonym,
                comment,
                generated_types,
                props,
                children,
                module,
            } = child;
            self.debug(&(tag, id, name, synonym, comment, generated_types, props));
            self.modules(module);
            self.children(children);
        }
    }

    fn external(&mut self, objects: &[ExternalObject]) {
        self.count(objects.len());
        for object in objects {
            let ExternalObject {
                kind,
                id,
                name,
                synonym,
                comment,
                generated_types,
                props,
                children,
                nested,
                modules,
                forms,
                templates: _,
            } = object;
            self.debug(&(kind, id, name, synonym, comment, generated_types, props));
            self.modules(modules);
            self.subs(forms);
            self.children(children);
            self.external(nested);
        }
    }

    fn objects(&mut self, objects: &[MdObject]) {
        self.count(objects.len());
        for object in objects {
            let MdObject {
                kind,
                id,
                name,
                synonym,
                comment,
                generated_types,
                this_node,
                props,
                children,
                forms,
                recalculations,
                external,
                subsystems,
                modules,
                form,
                templates: _,
                parts: _,
                template: _,
                flowchart: _,
            } = object;
            self.debug(&(kind, id, name, synonym, comment));
            self.debug(&(generated_types, this_node, props));
            self.modules(modules);
            self.form(form.as_ref());
            self.subs(forms);
            self.children(children);
            self.modules(recalculations.iter().filter_map(|r| r.module.as_ref()));
            self.external(external);
            self.objects(subsystems);
        }
    }
}

pub fn forms_token(cfg: &Configuration) -> String {
    let mut feed = Feed::default();
    feed.count(cfg.compat as usize);
    feed.debug(&cfg.props);
    feed.modules(&cfg.modules);
    feed.objects(&cfg.objects);
    if let Some(origin) = &cfg.xml_origin {
        for (path, file) in origin.files().filter(|(_, f)| f.part() == XmlPart::Forms) {
            feed.bytes(path.to_string_lossy().as_bytes());
            feed.bytes(file.bytes());
        }
    }
    for (form, layers) in super::adopted::all_layers(cfg) {
        feed.debug(&(form, layers));
    }
    super::session::hex_token(&feed.hash.finalize())
}
