pub mod call;
pub mod designer;
pub mod dump;
pub mod value;
pub mod wire;

use brace::Guid;

pub const IFACE_INFOBASE: &str = "ef207edb-9db6-4e8e-ad4b-d20992a2853a";
pub const IFACE_FILE_HOST: &str = "a2cf4e8a-06e2-4f81-92b3-604ea54ba92b";
pub const IFACE_FILE: &str = "002b0774-d19e-4181-851e-0aae08756463";
pub const IFACE_FILE_STAT: &str = "9a48ef48-7b0f-4ef3-8a6b-7551364edbcf";
pub const IFACE_SEANCE_STORAGE: &str = "90b77326-8e4a-4195-b980-d758277d1f03";

pub const IFACE_DATABASE_EX: &str = "a73a0756-4f0e-4645-bda4-ec823b433ff7";

pub const T_SDBL_RESULT: &str = "43af5878-fb79-4b77-9b06-e8d0ad7f83af";

pub const T_NUMBER: &str = "ba5edc33-8936-4212-9ed2-485e759203aa";
pub const T_BINARY: &str = "8c6750d8-d533-49ec-809f-d23ed076b978";
pub const T_OBJREF: &str = super::T_OBJREF;
pub const T_GUIDREF: &str = super::T_GUIDREF;
pub const T_FILE: &str = super::T_HTTP;
pub const T_FILESTAT: &str = "9d7032be-3b37-4e10-a2ad-60af91e82d91";
pub const T_CONFIG_VERSION: &str = "ea844702-78c4-45ba-a888-8e495f31300e";
pub const T_AUTH_GROUP: &str = "65556da9-7049-4f30-8393-f8171e1b3048";

pub const CTX_DESIGNER: &str = "67fe4b84-96b8-4219-afbb-afa54d8639cd";
pub const DESIGNER_APP: &str = "Designer";

pub(crate) fn guid(s: &str) -> Guid {
    Guid::parse(s).unwrap_or(Guid::NIL)
}
