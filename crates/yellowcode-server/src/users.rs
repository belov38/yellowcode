use appobj::{InfoBaseUserCard, SessionUser, UserNameKey, UserProperties};
use icu46_sys::{Collator, Strength};
use onecd::{BlobVal, Database, FieldType, Numeric, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use v8users::BslDate;
use v8users::password::Algorithm;
use v8users::user::UserData;
pub use yellowcode_core::service::thin::{UserRowError, UserRowWriter};

const MAX_USERS: usize = 10_000;
const MAX_TOTAL_DATA: usize = 64 * 1_048_576;
const MAX_CREDENTIAL_BYTES: usize = 1_048_576;

#[derive(Debug, thiserror::Error)]
pub enum DirectoryError {
    #[error("cannot read the V8USERS table")]
    Table,
    #[error("V8USERS exceeds the authentication directory limit")]
    Limit,
    #[error("V8USERS row {row}, user {name:?}: invalid user data: {why}")]
    Data {
        row: usize,
        name: String,
        why: String,
    },
    #[error("V8USERS row {row}: inconsistent user identity")]
    Identity { row: usize },
    #[error("V8USERS contains duplicate identities")]
    Duplicate,
    #[error("V8USERS row {row}: unsupported password algorithm")]
    PasswordAlgorithm { row: usize },
    #[error("cannot initialize user name collation")]
    Collation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid credentials")]
pub struct LoginError;

#[derive(Clone, Copy)]
pub struct Credentials<'a> {
    name: &'a str,
    password: &'a str,
}

impl<'a> Credentials<'a> {
    pub fn new(name: &'a str, password: &'a str) -> Self {
        Self { name, password }
    }
}

impl std::fmt::Debug for Credentials<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credentials(<redacted>)")
    }
}

struct Entry {
    user: SessionUser,
    id_cell: [u8; 16],
    standard: bool,
    password_set: bool,
    show_in_list: bool,
    properties: UserProperties,
    secrets: Option<appobj::UserSecrets>,
    upper_hash: String,
    algorithm: Algorithm,
    salt: String,
    salt_bytes: Option<[u8; 32]>,
    role_set: u32,
    password_changed_utc: Option<v8users::BslDate>,
}

#[derive(Clone)]
pub struct LoginRecord {
    pub user: SessionUser,
    pub standard: bool,
    pub algorithm: Algorithm,
    pub upper_hash: String,
    pub salt: Vec<u8>,
    pub role_set: u32,
    pub password_changed_utc: Option<v8users::BslDate>,
}

impl std::fmt::Debug for LoginRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginRecord")
            .field("user", &self.user.name)
            .field("standard", &self.standard)
            .field("algorithm", &self.algorithm)
            .field("role_set", &self.role_set)
            .finish_non_exhaustive()
    }
}

pub struct UserDirectory {
    users: RwLock<HashMap<Vec<u8>, Entry>>,
    collator: Arc<Mutex<Collator>>,
    base_algorithm: Result<BaseAlgorithm, &'static str>,
    rehashing: Mutex<()>,
    writer: Option<Arc<dyn UserRowWriter>>,
    refused: Mutex<HashSet<Vec<u8>>>,
    told: Mutex<HashSet<Vec<u8>>>,
    cards: std::sync::atomic::AtomicBool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rehash {
    Kept,
    Rewritten(Algorithm, Option<UserCard>),
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserCard(pub v8users::evcard::Node);

#[derive(Debug, thiserror::Error)]
pub enum RehashError {
    #[error("the password algorithm of the base is not known: {0}")]
    Base(&'static str),
    #[error("the process does not write the users of the base")]
    NoWriter,
    #[error("not observed: {0}")]
    NotObserved(&'static str),
    #[error("the row of the user is gone or holds another user")]
    Gone,
    #[error("the record of the user has no password algorithm the replica knows")]
    Algorithm,
    #[error("the stored record does not take the password of the login")]
    NotAccepted,
    #[error("the record of the user: {0}")]
    Record(v8users::Error),
    #[error("the local time of the server is not known")]
    Clock,
    #[error("no random salt")]
    Random,
    #[error("the writer of the base is busy")]
    Busy,
    #[error("the write: {0}")]
    Write(String),
}

impl RehashError {
    pub fn lasting(&self) -> bool {
        !matches!(
            self,
            RehashError::Clock
                | RehashError::Random
                | RehashError::Busy
                | RehashError::Record(v8users::Error::PasswordCase)
        )
    }
}

impl From<v8users::Error> for RehashError {
    fn from(e: v8users::Error) -> Self {
        match e {
            v8users::Error::NotObserved(what) => RehashError::NotObserved(what),
            e => RehashError::Record(e),
        }
    }
}

impl std::fmt::Debug for UserDirectory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserDirectory")
            .field("user_count", &self.read().len())
            .finish_non_exhaustive()
    }
}

fn name_key(collator: &Collator, name: &str) -> Result<Vec<u8>, DirectoryError> {
    let key = collator.sort_key(
        &name
            .trim_end_matches(' ')
            .encode_utf16()
            .collect::<Vec<_>>(),
    );
    if key.is_empty() {
        return Err(DirectoryError::Collation);
    }
    Ok(key)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct BaseAlgorithm {
    algorithm: Algorithm,
    set: bool,
}

fn base_algorithm(read: &onecd::ReadTxn) -> Result<BaseAlgorithm, &'static str> {
    let params = read
        .table("PARAMS")
        .map_err(|_| "the base has no table PARAMS")?;
    let column = |name| params.descr().field(name).map(|(i, _)| i);
    let (Some(file), Some(part), Some(bytes)) =
        (column("FILENAME"), column("PARTNO"), column("BINARYDATA"))
    else {
        return Err("PARAMS of another layout");
    };
    let mut found = None;
    for (row, item) in params.scan().enumerate() {
        if row >= 100_000 {
            return Err("PARAMS exceeds the limit of the reader");
        }
        let (_, values) = item.map_err(|_| "PARAMS cannot be read")?;
        let Some(Value::Char(name) | Value::VarChar(name)) = values.get(file) else {
            return Err("PARAMS of another layout");
        };
        if !name.trim_end().eq_ignore_ascii_case("ibparams.inf") {
            continue;
        }
        if found.is_some() || values.get(part) != Some(&Value::Numeric(Numeric::from_i64(0))) {
            return Err("ibparams.inf of several parts");
        }
        found = Some(match values.get(bytes) {
            Some(Value::Image(BlobVal::Ref(r))) if (r.len as usize) <= v8users::MAX_DATA_BYTES => {
                params
                    .blob_bytes(*r)
                    .map_err(|_| "ibparams.inf cannot be read")?
            }
            _ => return Err("ibparams.inf of another layout"),
        });
    }
    let found = found.ok_or("the base has no PARAMS/ibparams.inf")?;
    if before_algorithms(&found) {
        return Ok(BaseAlgorithm {
            algorithm: Algorithm::Sha1,
            set: false,
        });
    }
    v8users::rehash::base_algorithm(&found)
        .map(|algorithm| BaseAlgorithm {
            algorithm,
            set: true,
        })
        .map_err(|_| "field 22 of ibparams.inf is not an algorithm the replica knows")
}

fn before_algorithms(ibparams: &[u8]) -> bool {
    let Some(tree) = std::str::from_utf8(ibparams)
        .ok()
        .map(|t| t.strip_prefix('\u{feff}').unwrap_or(t))
        .and_then(|t| brace::parse(t).ok())
    else {
        return false;
    };
    tree.as_list()
        .is_some_and(|f| f.len() <= 22 && f.first().and_then(brace::Node::as_u32) == Some(20))
}

fn refresh(entry: &mut Entry, data: &UserData) -> Result<(), RehashError> {
    entry.algorithm = v8users::rehash::algorithm(data).ok_or(RehashError::Algorithm)?;
    entry.upper_hash = data.hashes().upper;
    entry.salt_bytes = data.secret32();
    entry.salt = entry
        .salt_bytes
        .map(|b| v8users::password::salt_text(&b))
        .unwrap_or_default();
    Ok(())
}

type Write = (Vec<u8>, onecd::DateTime, Option<UserCard>);

fn rewritten(
    stored: &[u8],
    uuid: &v8users::Uuid16,
    name: &str,
    base: Algorithm,
    password: &str,
    cards: bool,
    now_local: impl FnOnce() -> Option<BslDate>,
) -> Result<(UserData, Option<Write>), RehashError> {
    let data = UserData::parse(&v8users::data::decode(stored)?.text)?;
    if data.id().as_ref() != Some(uuid) || data.name() != Some(name) {
        return Err(RehashError::Gone);
    }
    let algorithm = v8users::rehash::algorithm(&data).ok_or(RehashError::Algorithm)?;
    let salt = data
        .secret32()
        .map(|b| v8users::password::salt_text(&b))
        .unwrap_or_default();
    if !data.std_auth()
        || !v8users::password::login_matches_with(algorithm, &data.hashes().upper, &salt, password)
    {
        return Err(RehashError::NotAccepted);
    }
    if algorithm == base {
        return Ok((data, None));
    }
    let mut salt = [0u8; 32];
    rand::TryRngCore::try_fill_bytes(&mut rand::rngs::OsRng, &mut salt)
        .map_err(|_| RehashError::Random)?;
    let now = now_local().ok_or(RehashError::Clock)?;
    let now =
        BslDate::from_ticks(now.ticks() - i64::from(now.frac_ticks())).ok_or(RehashError::Clock)?;
    let new = v8users::rehash::rehash(&data, base, password, &salt, now)?
        .ok_or(RehashError::Algorithm)?;
    let card = match v8users::evcard::event_data(&new, true) {
        Ok(card) => Some(UserCard(card)),
        Err(e) if cards => return Err(e.into()),
        Err(_) => None,
    };
    let bytes = v8users::data::encode(&new.to_text(), &v8users::new_key())?;
    let changed = ibschema::values::datetime_from_ticks(
        u64::try_from(now.ticks()).map_err(|_| RehashError::Clock)?,
    )
    .map_err(|_| RehashError::Clock)?;
    Ok((new, Some((bytes, changed, card))))
}

fn unset(id: &str) -> bool {
    id.is_empty() || id.bytes().all(|b| matches!(b, b'0' | b'-'))
}

impl UserDirectory {
    pub fn load(db: &Database) -> Result<Self, DirectoryError> {
        let collator = Collator::new(&db.info().locale, Strength::Secondary)
            .map_err(|_| DirectoryError::Collation)?;
        let read = db.read();
        let table = read.table("V8USERS").map_err(|_| DirectoryError::Table)?;
        let column = |name| table.descr().field(name).ok_or(DirectoryError::Table);
        let ((id_col, id), (name_col, name), (data_col, data)) =
            (column("ID")?, column("NAME")?, column("DATA")?);
        if id.ty != FieldType::B
            || id.length != 16
            || !name.ty.is_string()
            || !matches!(data.ty, FieldType::I | FieldType::B | FieldType::VB)
        {
            return Err(DirectoryError::Table);
        }
        let mut users = HashMap::new();
        let mut identities = HashSet::new();
        let mut total = 0usize;
        for (row, item) in table.scan().enumerate() {
            if row >= MAX_USERS {
                return Err(DirectoryError::Limit);
            }
            let (_, values) = item.map_err(|_| DirectoryError::Table)?;
            let inconsistent = || DirectoryError::Identity { row };
            let id_cell: [u8; 16] = match values.get(id_col) {
                Some(Value::Binary(bytes)) => {
                    bytes.as_slice().try_into().map_err(|_| inconsistent())?
                }
                _ => return Err(inconsistent()),
            };
            let physical_id = ibschema::values::RefId(id_cell).to_uuid();
            let physical_name = match values.get(name_col) {
                Some(Value::Char(name) | Value::VarChar(name)) => name,
                _ => return Err(inconsistent()),
            };
            let bad = |why: String| DirectoryError::Data {
                row,
                name: physical_name.to_string(),
                why,
            };
            let no_data = || bad("DATA is not a binary value".into());
            let fault = |e: v8users::Error| {
                bad(match e {
                    v8users::Error::Text(_) | v8users::Error::Source(_) => {
                        "DATA text does not parse".into()
                    }
                    e => e.to_string(),
                })
            };
            let value = values.get(data_col).ok_or_else(no_data)?;
            let len = match value {
                Value::Image(BlobVal::Ref(r)) => r.len as usize,
                Value::Image(BlobVal::Data(bytes)) | Value::Binary(bytes) => bytes.len(),
                _ => return Err(no_data()),
            };
            total = total
                .checked_add(len)
                .filter(|n| *n <= MAX_TOTAL_DATA)
                .ok_or(DirectoryError::Limit)?;
            if len > v8users::MAX_DATA_BYTES {
                return Err(DirectoryError::Limit);
            }
            let blob = match value {
                Value::Image(BlobVal::Ref(r)) => table
                    .blob_bytes(*r)
                    .map_err(|_| bad("DATA cannot be read from the file".into()))?,
                Value::Image(BlobVal::Data(bytes)) | Value::Binary(bytes) => bytes.clone(),
                _ => return Err(no_data()),
            };
            let text = v8users::data::decode(&blob).map_err(fault)?;
            let data = UserData::parse(&text.text).map_err(fault)?;
            let card = data.card().map_err(fault)?;
            if data.id() != Some(physical_id) || data.name() != Some(physical_name.as_str()) {
                return Err(inconsistent());
            }
            if !identities.insert(physical_id) {
                return Err(DirectoryError::Duplicate);
            }
            let Some(algorithm) = Algorithm::from_code(card.password_hash_algorithm) else {
                return Err(DirectoryError::PasswordAlgorithm { row });
            };
            let hashes = data.hashes();
            if card.is_service() {
                if !physical_name.is_empty()
                    || !card.full_name.is_empty()
                    || !card.roles.is_empty()
                    || data.has_password_material().map_err(fault)?
                {
                    return Err(inconsistent());
                }
                continue;
            }
            if physical_name.is_empty() || physical_id.is_nil() {
                return Err(inconsistent());
            }
            let key = name_key(&collator, physical_name)?;
            let properties = UserProperties {
                of_data_area: !card.data_separation.is_empty(),
                os_auth: card.authentication.os,
                openid_auth: card.authentication.openid,
                openid_connect_auth: card.authentication.openid_connect,
                access_token_auth: card.authentication.access_token,
                qr_code_auth: card.authentication.qr_code,
                email_auth: card.authentication.email,
                cannot_change_password: card.cannot_change_password,
                cannot_recover_password: card.cannot_recover_password,
                password_does_not_satisfy_requirements: card.password_does_not_satisfy_requirements,
                unsafe_operation_protection: card.unsafe_operation_protection,
                no_email: card.email.is_empty(),
                no_language: unset(&card.language),
                language: brace::Guid::parse(&card.language).filter(|g| !g.is_nil()),
                no_interface: unset(&card.default_interface),
                no_password_policy: card.password_policy.is_empty(),
                no_os_user: card.os_user.is_empty(),
                run_mode: v8users::evcard::run_mode(card.run_mode),
                sha1_password: algorithm == Algorithm::Sha1,
                no_second_factor: card.second_factor_processing == 1,
                second_factor: data.second_factor(),
                password_set_utc: data.password_changed_utc(),
            };
            let secrets =
                (base_algorithm(&read).is_ok_and(|b| b.algorithm == algorithm)).then(|| {
                    appobj::UserSecrets {
                        text: data.internal_text().map(Arc::new),
                        stored_password: data.stored_password().into(),
                    }
                });
            let entry = Entry {
                user: SessionUser {
                    uuid: physical_id,
                    name: physical_name.clone(),
                    full_name: card.full_name,
                    roles: data.roles(),
                    no_users: false,
                },
                id_cell,
                standard: data.std_auth(),
                password_set: data.password_set(),
                show_in_list: data.show_in_list(),
                properties,
                secrets,
                upper_hash: hashes.upper,
                algorithm,
                salt: data
                    .secret32()
                    .map(|b| v8users::password::salt_text(&b))
                    .unwrap_or_default(),
                salt_bytes: data.secret32(),
                role_set: card.role_set,
                password_changed_utc: data.password_changed_utc(),
            };
            if users.insert(key, entry).is_some() {
                return Err(DirectoryError::Duplicate);
            }
        }
        Ok(Self {
            users: RwLock::new(users),
            collator: Arc::new(Mutex::new(collator)),
            base_algorithm: base_algorithm(&read),
            rehashing: Mutex::new(()),
            writer: None,
            refused: Mutex::new(HashSet::new()),
            told: Mutex::new(HashSet::new()),
            cards: std::sync::atomic::AtomicBool::new(true),
        })
    }

    pub fn with_cards(&self, cards: bool) {
        self.cards.store(cards, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn with_writer(mut self, writer: Arc<dyn UserRowWriter>) -> Self {
        self.writer = Some(writer);
        self
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, HashMap<Vec<u8>, Entry>> {
        self.users.read().unwrap_or_else(|p| p.into_inner())
    }

    fn key(&self, name: &str) -> Option<Vec<u8>> {
        name_key(
            &self.collator.lock().unwrap_or_else(|p| p.into_inner()),
            name,
        )
        .ok()
    }

    pub fn cards(&self) -> Vec<InfoBaseUserCard> {
        self.read()
            .values()
            .map(|e| InfoBaseUserCard {
                user: e.user.clone(),
                standard_auth: e.standard,
                password_set: e.password_set,
                show_in_list: e.show_in_list,
                properties: Some(e.properties),
                secrets: e.secrets.clone(),
            })
            .collect()
    }

    pub fn name_key(&self) -> UserNameKey {
        let collator = self.collator.clone();
        Arc::new(move |name: &str| {
            name_key(&collator.lock().unwrap_or_else(|p| p.into_inner()), name).ok()
        })
    }

    pub fn stored_password_of(&self) -> appobj::StoredPasswordOf {
        let base = self.base_algorithm();
        Arc::new(move |password, upper, algorithm| {
            let algorithm = match algorithm {
                None => base?,
                Some(code) => Algorithm::from_code(u32::from(code))?,
            };
            let salt = if algorithm == Algorithm::Sha1 {
                String::new()
            } else {
                let mut salt = [0u8; 32];
                rand::fill(&mut salt[..]);
                v8users::password::salt_text(&salt)
            };
            let hash = |text| v8users::password::stored_hash(algorithm, text, &salt);
            let (plain, upper) = (hash(password), hash(upper));
            Some(match algorithm {
                Algorithm::Sha1 => format!("{plain},{upper}"),
                _ => format!("{plain},{upper},{},{salt}", algorithm.code()),
            })
        })
    }

    pub fn authenticate(
        &self,
        credentials: Option<Credentials<'_>>,
    ) -> Result<SessionUser, LoginError> {
        let Some(credentials) = credentials else {
            return if self.read().is_empty() {
                Ok(SessionUser {
                    uuid: evlog::UserRef::nobody().uuid,
                    name: String::new(),
                    full_name: String::new(),
                    roles: Vec::new(),
                    no_users: true,
                })
            } else {
                Err(LoginError)
            };
        };
        if credentials.name.is_empty()
            || credentials
                .name
                .len()
                .saturating_add(credentials.password.len())
                > MAX_CREDENTIAL_BYTES
        {
            return Err(LoginError);
        }
        let key = self.key(credentials.name).ok_or(LoginError)?;
        let users = self.read();
        let user = users.get(&key).ok_or(LoginError)?;
        if user.standard
            && v8users::password::login_matches_with(
                user.algorithm,
                &user.upper_hash,
                &user.salt,
                credentials.password,
            )
        {
            Ok(user.user.clone())
        } else {
            Err(LoginError)
        }
    }

    pub fn base_algorithm(&self) -> Option<Algorithm> {
        self.base_algorithm.ok().map(|b| b.algorithm)
    }

    pub fn rehash_after_login(
        &self,
        credentials: Credentials<'_>,
        wait: Duration,
        now_local: impl FnOnce() -> Option<BslDate>,
    ) -> Result<Rehash, RehashError> {
        let Some(key) = self.key(credentials.name) else {
            return Err(RehashError::Gone);
        };
        let result = self.rehash_key(&key, credentials.password, None, wait, now_local);
        if let Err(e) = &result
            && e.lasting()
        {
            self.refused
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(key);
        }
        result
    }

    pub fn refuse_rehash(
        &self,
        credentials: Credentials<'_>,
        why: &'static str,
    ) -> Result<Rehash, RehashError> {
        let Some(key) = self.key(credentials.name) else {
            return Err(RehashError::Gone);
        };
        let result = self.rehash_key(
            &key,
            credentials.password,
            Some(why),
            Duration::ZERO,
            || None,
        );
        if matches!(result, Err(RehashError::NotObserved(_)))
            && !self
                .told
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(key)
        {
            return Ok(Rehash::Refused);
        }
        result
    }

    fn rehash_key(
        &self,
        key: &[u8],
        password: &str,
        not_observed: Option<&'static str>,
        wait: Duration,
        now_local: impl FnOnce() -> Option<BslDate>,
    ) -> Result<Rehash, RehashError> {
        let needed = |users: &HashMap<Vec<u8>, Entry>| -> Result<Option<_>, RehashError> {
            let entry = users.get(key).ok_or(RehashError::Gone)?;
            if password.is_empty() {
                return Ok(None);
            }
            let BaseAlgorithm {
                algorithm: base,
                set,
            } = self.base_algorithm.map_err(RehashError::Base)?;
            if !set && entry.algorithm != base {
                return Err(RehashError::Base(
                    "the base keeps no setting of the password algorithm",
                ));
            }
            Ok((entry.algorithm != base).then(|| {
                (
                    base,
                    entry.user.uuid,
                    entry.user.name.clone(),
                    entry.id_cell,
                )
            }))
        };
        if self
            .refused
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains(key)
        {
            return Ok(Rehash::Refused);
        }
        if needed(&self.read())?.is_none() {
            return Ok(Rehash::Kept);
        }
        if let Some(why) = not_observed {
            return Err(RehashError::NotObserved(why));
        }
        let writer = self.writer.as_ref().ok_or(RehashError::NoWriter)?;
        let _one = self.rehashing.lock().unwrap_or_else(|p| p.into_inner());
        let Some((base, uuid, name, id_cell)) = needed(&self.read())? else {
            return Ok(Rehash::Kept);
        };
        let cards = self.cards.load(std::sync::atomic::Ordering::SeqCst);
        let mut now_local = Some(now_local);
        let mut outcome = Err(RehashError::Gone);
        let found = writer
            .rewrite(&id_cell, wait, &mut |stored| {
                let step = rewritten(stored, &uuid, &name, base, password, cards, || {
                    now_local.take().and_then(|f| f())
                });
                match step {
                    Ok((data, write)) => {
                        let (done, write) = match write {
                            Some((bytes, changed, card)) => {
                                (Rehash::Rewritten(base, card), Some((bytes, changed)))
                            }
                            None => (Rehash::Kept, None),
                        };
                        outcome = Ok((data, done));
                        write
                    }
                    Err(e) => {
                        outcome = Err(e);
                        None
                    }
                }
            })
            .map_err(|e| match e {
                UserRowError::Busy => RehashError::Busy,
                UserRowError::Other(why) => RehashError::Write(why),
            })?;
        if !found {
            return Err(RehashError::Gone);
        }
        let (data, done) = outcome?;
        let mut users = self.users.write().unwrap_or_else(|p| p.into_inner());
        let entry = users.get_mut(key).ok_or(RehashError::Gone)?;
        refresh(entry, &data)?;
        Ok(done)
    }

    pub fn has_users(&self) -> bool {
        !self.read().is_empty()
    }

    pub fn login_record(&self, name: &str) -> Option<LoginRecord> {
        if name.is_empty() || name.len() > MAX_CREDENTIAL_BYTES {
            return None;
        }
        let key = self.key(name)?;
        let users = self.read();
        let e = users.get(&key)?;
        Some(LoginRecord {
            user: e.user.clone(),
            standard: e.standard,
            algorithm: e.algorithm,
            upper_hash: e.upper_hash.clone(),
            salt: e.salt_bytes.map(|b| b.to_vec()).unwrap_or_default(),
            role_set: e.role_set,
            password_changed_utc: e.password_changed_utc,
        })
    }
}
