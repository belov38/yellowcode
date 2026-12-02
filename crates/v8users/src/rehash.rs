use crate::layout::Layout;
use crate::password::{Algorithm, salt_text, stored_hash, upper};
use crate::user::{UserData, date_node};
use crate::{BslDate, Error};
use brace::Node;

const F_HASH: usize = 12;
const F_HASH_UPPER: usize = 13;
const F_CHANGED: usize = 16;
const F_HISTORY: usize = 30;
const F_ALGORITHM: usize = 32;
const F_SALT: usize = 33;
const MAX_HISTORY: u32 = 99;

const IBPARAMS_VERSION: u32 = 20;

pub fn base_algorithm(ibparams: &[u8]) -> Result<Algorithm, Error> {
    let text = std::str::from_utf8(ibparams).map_err(|_| Error::NotUtf8)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    crate::layout::bound_text(text)?;
    let tree = brace::parse(text)?;
    let fields = tree.as_list().ok_or(Error::NotList)?;
    if fields.first().and_then(Node::as_u32) != Some(IBPARAMS_VERSION) {
        return Err(Error::BadField(0));
    }
    fields
        .get(22)
        .and_then(Node::as_u32)
        .and_then(Algorithm::from_code)
        .ok_or(Error::BadField(22))
}

pub fn algorithm(data: &UserData) -> Option<Algorithm> {
    let fields = data.tree.as_list()?;
    Layout::read(fields)
        .ok()?
        .at(fields, F_ALGORITHM)?
        .as_u32()
        .and_then(Algorithm::from_code)
}

pub fn rehash(
    data: &UserData,
    base: Algorithm,
    password: &str,
    salt: &[u8; 32],
    changed_local: BslDate,
) -> Result<Option<UserData>, Error> {
    let fields = data.tree.as_list().ok_or(Error::NotList)?;
    let layout = Layout::read(fields)?;
    let current = layout
        .at(fields, F_ALGORITHM)
        .ok_or(Error::BadField(F_ALGORITHM))?
        .as_u32()
        .and_then(Algorithm::from_code)
        .ok_or(Error::BadField(F_ALGORITHM))?;
    if current == base || password.is_empty() {
        return Ok(None);
    }
    let old_salt = layout
        .at(fields, F_SALT)
        .and_then(Node::as_str)
        .ok_or(Error::BadField(F_SALT))?;
    let first = layout
        .at(fields, F_HASH)
        .and_then(Node::as_str)
        .ok_or(Error::BadField(F_HASH))?;
    if stored_hash(current, password, old_salt) != first {
        return Err(Error::PasswordCase);
    }
    if changed_local.frac_ticks() != 0 {
        return Err(Error::FractionalChanged);
    }
    let count = layout
        .at(fields, F_HISTORY)
        .and_then(Node::as_u32)
        .ok_or(Error::BadField(F_HISTORY))?;
    if count >= MAX_HISTORY {
        return Err(Error::BadField(F_HISTORY));
    }
    let salt = if base == Algorithm::Sha1 {
        String::new()
    } else {
        salt_text(salt)
    };
    let hash = stored_hash(base, password, &salt);
    let entry = if base == Algorithm::Sha1 {
        hash.clone()
    } else {
        format!("{hash}:{}:{salt}", base.code())
    };
    let position = |logical: usize| {
        let node = layout.at(fields, logical).ok_or(Error::BadField(logical))?;
        fields
            .iter()
            .position(|f| std::ptr::eq(f, node))
            .ok_or(Error::BadField(logical))
    };
    let replace = [
        (position(F_HASH)?, Node::str(&hash)),
        (
            position(F_HASH_UPPER)?,
            Node::str(stored_hash(base, &upper(password), &salt)),
        ),
        (position(F_CHANGED)?, date_node(changed_local)),
        (position(F_HISTORY)?, Node::int(i64::from(count) + 1)),
        (position(F_ALGORITHM)?, Node::int(i64::from(base.code()))),
        (position(F_SALT)?, Node::str(&salt)),
    ];
    let end = position(F_ALGORITHM)?;
    let mut edited = fields.to_vec();
    for (at, value) in replace {
        *edited.get_mut(at).ok_or(Error::BadField(at))? = value;
    }
    edited.insert(end, Node::str(&entry));
    UserData::parse(&brace::to_text(&Node::list(edited))).map(Some)
}
