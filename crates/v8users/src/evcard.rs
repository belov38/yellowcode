use crate::Error;
use crate::layout::Layout;
use crate::user::UserData;
pub use brace::Node;

pub const CARD_CODE: i64 = 65534;

const METADATA_CLASS: &str = "fc01b5df-97fe-449b-83d4-218a090e681e";
const NIL: &str = "00000000-0000-0000-0000-000000000000";

fn tagged(tag: &str, v: Node) -> Node {
    Node::list(vec![Node::str(tag), v])
}

fn boolean(b: bool) -> Node {
    tagged("B", Node::int(i64::from(b)))
}

fn string(s: &str) -> Node {
    tagged("S", Node::str(s))
}

fn metadata(uuid: &str) -> Node {
    tagged(
        "O",
        Node::list(vec![
            Node::str("#"),
            Node::atom(METADATA_CLASS),
            Node::atom(uuid),
        ]),
    )
}

fn array(items: Vec<Node>) -> Node {
    let mut inner = vec![Node::int(items.len() as i64)];
    inner.extend(items);
    tagged("A", Node::list(inner))
}

fn algorithm_name(code: u32) -> Option<&'static str> {
    Some(match code {
        0 => "SHA1",
        1 => "SHA256",
        2 => "SHA512",
        3 => "PBKDF2SHA256",
        _ => return None,
    })
}

pub fn run_mode(code: u32) -> Option<&'static str> {
    match code {
        2 => Some("Авто"),
        1 => Some("УправляемоеПриложение"),
        _ => None,
    }
}

pub fn event_card(data: &UserData, stored: bool) -> Result<Vec<Node>, Error> {
    let card = data.card()?;
    let fields = data.tree.as_list().ok_or(Error::NotList)?;
    let layout = Layout::read(fields)?;
    let at = |i: usize| layout.at(fields, i);
    let refuse = Error::NotObserved;
    let flag = |i: usize| at(i).and_then(Node::as_bool);
    let number = |i: usize| at(i).and_then(Node::as_u32);
    if at(4)
        .and_then(Node::text)
        .is_some_and(|t| !t.is_empty() && t != NIL)
    {
        return Err(refuse("основной интерфейс пользователя"));
    }
    if number(17) != Some(0) || number(27) != Some(0) {
        return Err(refuse("разделение данных пользователя"));
    }
    if at(19).and_then(Node::as_list).map(<[Node]>::len) != Some(1)
        || at(21).and_then(Node::as_list).map(<[Node]>::len) != Some(1)
    {
        return Err(refuse("поля 19 и 21 записи пользователя не пусты"));
    }
    if number(22) != Some(1) {
        return Err(refuse("обработка второго фактора аутентификации"));
    }
    if flag(24) != Some(true) {
        return Err(refuse("пользователю разрешено восстанавливать пароль"));
    }
    for i in [34, 35, 36] {
        if flag(i).is_some_and(|b| b) {
            return Err(refuse("флаги 34–36 записи пользователя"));
        }
    }
    if at(37).and_then(Node::text).is_some_and(|t| !t.is_empty()) {
        return Err(refuse("поле 37 записи пользователя"));
    }
    let mode = number(14)
        .and_then(run_mode)
        .ok_or(refuse("режим запуска пользователя"))?;
    let algorithm = number(32)
        .and_then(algorithm_name)
        .ok_or(refuse("алгоритм пароля пользователя"))?;
    let password_date = at(29).and_then(Node::as_atom).ok_or(Error::BadField(29))?;
    let language = match at(6).and_then(Node::text) {
        None | Some("") => NIL.to_owned(),
        Some(t) => t.to_owned(),
    };
    let os_user = if card.os_user.is_empty() {
        String::new()
    } else {
        format!("\\\\{}", card.os_user)
    };
    let roles = data
        .roles()
        .iter()
        .map(|r| metadata(&r.to_string()))
        .collect();
    Ok(vec![
        boolean(card.authentication.os),
        boolean(card.authentication.standard),
        boolean(card.cannot_change_password),
        string(&card.name),
        metadata(&language),
        boolean(stored),
        boolean(card.password_set),
        boolean(card.show_in_list),
        string(&card.full_name),
        string(&os_user),
        string(mode),
        array(roles),
        boolean(card.authentication.openid),
        boolean(card.unsafe_operation_protection),
        array(Vec::new()),
        string("НеИспользовать"),
        boolean(true),
        string(&card.email),
        boolean(card.authentication.openid_connect),
        boolean(card.authentication.access_token),
        array(Vec::new()),
        string(&card.password_policy),
        tagged("D", Node::atom(password_date)),
        string(algorithm),
        boolean(false),
        boolean(false),
        boolean(false),
    ])
}

pub fn event_data(data: &UserData, stored: bool) -> Result<Node, Error> {
    let mut inner = vec![Node::int(CARD_CODE)];
    inner.extend(event_card(data, stored)?);
    Ok(tagged("P", Node::list(inner)))
}
