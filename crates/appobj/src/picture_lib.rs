use crate::Application;
use bsl_stdlib::{PictureNames, picture_library};
use bsl_vm::{HostError, Registry};
use md_model::MdKind;
use std::sync::Arc;

const PROPERTY_RU: &str = "БиблиотекаКартинок";

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let Some(property) = reg.catalog().find_global_property(PROPERTY_RU) else {
        return;
    };
    let (ru, en) = (property.name_ru.clone(), property.name_en.clone());
    let names = Arc::new(
        PictureNames::new(
            app.model()
                .config
                .of_kind(MdKind::CommonPicture)
                .map(|o| (o.name.clone(), *o.id.as_bytes())),
        )
        .with_platform(platform_pictures())
        .with_platform_ids(platform_picture_ids())
        .with_data(picture_files(app)),
    );
    if picture_library(&names).is_none() {
        return;
    }
    reg.global_prop(
        &ru,
        &en,
        Arc::new(move |_| {
            picture_library(&names).ok_or_else(|| {
                HostError::not_implemented("Глобальный контекст", PROPERTY_RU).into()
            })
        }),
    );
}

#[allow(
    clippy::type_complexity,
    reason = "the type of `bsl_stdlib::ui::picture_lib::PictureData`, not re-exported"
)]
fn picture_files(
    app: &Arc<Application>,
) -> Arc<dyn Fn(&[u8; 16]) -> Option<(Arc<[u8]>, bool)> + Send + Sync> {
    let app = Arc::downgrade(app);
    Arc::new(move |g: &[u8; 16]| {
        let app = app.upgrade()?;
        let picture = app
            .model()
            .config
            .common_picture_by_id(brace::Guid::from_bytes(*g))?;
        let transparent = picture.load_transparent || picture.transparent_pixel.is_some();
        Some((Arc::from(picture.data.as_slice()), transparent))
    })
}

const NOT_IN_THE_TABLE: [(&str, &str); 6] = [
    ("167a160b-fa48-4337-87ab-7e0fe95c4b5a", "DeleteListItem"),
    ("da0c4924-973c-4ef0-9dcf-f1fc3307e5e2", "ChangeListItem"),
    ("7168f070-087c-448e-ae3a-6740f424076a", "ChooseFromList"),
    (
        "6cbf8f9a-3d2f-427b-bfce-5e2bc7a8589d",
        "DeleteListItemDirectly",
    ),
    (
        "4bf588d5-b8d8-47fd-8f41-eb9b668981ce",
        "SetListItemDeletionMark",
    ),
    ("ea3383df-7098-42f2-ba46-2fc891f799cb", "NewFolder"),
];

fn std_picture_rows() -> Vec<(String, String)> {
    let Some((_, table)) = mdschema::static_schema()
        .tables()
        .iter()
        .find(|(file, _)| *file == "std_pictures.json")
    else {
        return Vec::new();
    };
    let Some(rows) = table.get("std_pictures").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|(key, name)| Some((key.to_string(), name.as_str()?.to_string())))
        .collect()
}

pub fn std_picture_name(g: &[u8; 16]) -> Option<String> {
    platform_pictures()
        .into_iter()
        .find(|(_, x)| x == g)
        .map(|(name, _)| name)
}

pub fn std_picture_name_by_id(id: i32) -> Option<String> {
    platform_picture_ids()
        .into_iter()
        .find(|(_, x)| *x == id)
        .map(|(name, _)| name)
}

fn platform_picture_ids() -> Vec<(String, i32)> {
    std_picture_rows()
        .into_iter()
        .filter_map(|(key, name)| {
            let id: i32 = key.parse().ok()?;
            (id < 0).then_some((name, id))
        })
        .collect()
}

fn platform_pictures() -> Vec<(String, [u8; 16])> {
    let Some((_, table)) = mdschema::static_schema()
        .tables()
        .iter()
        .find(|(file, _)| *file == "std_pictures.json")
    else {
        return Vec::new();
    };
    let Some(rows) = table.get("std_pictures").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|(key, name)| {
            let g = brace::Guid::parse(key)?;
            Some((name.as_str()?.to_string(), *g.as_bytes()))
        })
        .chain(
            NOT_IN_THE_TABLE.iter().filter_map(|(g, name)| {
                Some((name.to_string(), *brace::Guid::parse(g)?.as_bytes()))
            }),
        )
        .collect()
}
