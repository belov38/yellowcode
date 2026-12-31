use brace::Node;

use crate::layout::Layout;
use crate::user::UserData;

impl UserData {
    pub fn internal_text(&self) -> Option<Node> {
        let r = self.tree.as_list()?;
        let at = |i: usize| r.get(i).cloned();
        let nil = "00000000-0000-0000-0000-000000000000";
        let zero = |i: usize| {
            r.get(i)
                .and_then(Node::as_list)
                .is_some_and(|l| l.len() == 1 && l.first().and_then(Node::text) == Some("0"))
        };
        let plain = [
            (4, nil),
            (9, ""),
            (10, "0"),
            (17, "0"),
            (18, "0"),
            (20, "1"),
            (22, "1"),
            (23, "0"),
            (24, "1"),
            (26, "0"),
            (27, "0"),
        ];
        let language = r.get(6).and_then(Node::text);
        if r.len() < 38
            || !language.is_some_and(|l| brace::Guid::parse(l).is_some())
            || !plain
                .iter()
                .all(|(i, v)| r.get(*i).and_then(Node::text) == Some(*v))
            || !zero(19)
            || !zero(21)
        {
            return None;
        }
        let mut out: Vec<Node> = r.get(..6)?.to_vec();
        out.push(at(19)?);
        out.extend([at(6)?, at(7)?, at(8)?]);
        out.push(Node::list(vec![Node::atom("#base64:")]));
        out.extend([at(10)?, at(11)?, at(14)?, at(15)?, at(19)?]);
        out.extend([at(12)?, at(13)?, at(16)?, at(17)?, at(20)?, at(18)?]);
        out.extend([at(22)?, at(25)?, at(26)?, at(21)?, at(28)?]);
        out.extend(r.get(29..)?.iter().cloned());
        Some(Node::list(out))
    }

    pub fn stored_password(&self) -> String {
        if !self.password_set() {
            return String::new();
        }
        let h = self.hashes();
        if h.plain.is_empty() && h.upper.is_empty() {
            return String::new();
        }
        let fields = self.tree.as_list().unwrap_or_default();
        let layout = Layout::read(fields).ok();
        let field = |i| layout.as_ref().and_then(|l| l.at(fields, i));
        match field(32).and_then(Node::as_u32) {
            None | Some(0) => format!("{},{}", h.plain, h.upper),
            Some(algorithm) => {
                let salt = field(33).and_then(Node::as_str).unwrap_or_default();
                format!("{},{},{algorithm},{salt}", h.plain, h.upper)
            }
        }
    }

    pub fn second_factor(&self) -> bool {
        let fields = self.tree.as_list().unwrap_or_default();
        let Ok(layout) = Layout::read(fields) else {
            return true;
        };
        let field = |i| layout.at(fields, i);
        let settings = field(21).is_some_and(|n| n.as_list().is_none_or(|l| l.len() != 1));
        settings || field(22).is_some_and(|n| n.as_u32() != Some(1))
    }
}
