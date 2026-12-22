use bsl_vm::{Arg, Execution, Value};
use yellowcode_core::service::pictures::zip_entry;

const MAX_FILE: u64 = 256 * 1024 * 1024;

const NS_BUNDLE: &str = "http://v8.1c.ru/8.2/addin/bundle";

#[derive(Debug, PartialEq, Eq)]
pub struct Component {
    pub bytes: Vec<u8>,
    pub target: String,
    pub path: String,
    pub kind: Option<&'static str>,
}

fn system(os: &str) -> Option<(&'static str, &'static str)> {
    Some(match os.to_lowercase().as_str() {
        "" | "win64" => ("Windows", "x86_64"),
        "win32" => ("Windows", "i386"),
        "linux i686" | "linux i686 on x86_64" => ("Linux", "i386"),
        "linux x86_64" => ("Linux", "x86_64"),
        "linux arm64" => ("Linux", "ARM64"),
        "linux e2k" => ("Linux", "E2K"),
        "macintel" => ("MacOS", "x86_64"),
        "android arm" => ("Android", "ARM"),
        "android x86" => ("Android", "i386"),
        "android arm64" => ("Android", "ARM64"),
        "android x86_64" => ("Android", "x86_64"),
        "ios" => ("iOS", "Universal"),
        _ => return None,
    })
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

pub fn choose(
    bytes: &[u8],
    os: &str,
    client: &str,
    version: &str,
) -> Result<Option<Component>, String> {
    let Some((os_name, arch)) = system(os) else {
        return Ok(None);
    };
    let Some(manifest) = zip_entry(bytes, "MANIFEST.XML", MAX_FILE)? else {
        return Ok(None);
    };
    let text = String::from_utf8_lossy(&manifest);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("MANIFEST.XML: {e}"))?;
    let root = doc.root_element();
    if !root.has_tag_name((NS_BUNDLE, "bundle")) {
        return Err("MANIFEST.XML: the root is not a bundle".to_string());
    }
    for c in root
        .children()
        .filter(|c| c.has_tag_name((NS_BUNDLE, "component")))
    {
        let a = |name: &str| c.attribute(name).unwrap_or("");
        if !same(a("os"), os_name) || !same(a("arch"), arch) {
            continue;
        }
        if os_name == "iOS" && same(a("buildType"), "release") {
            continue;
        }
        if os_name == "Android" && same(a("codeType"), "java") != same(version, "APK") {
            continue;
        }
        let kind = if client.is_empty() {
            match a("type").to_lowercase().as_str() {
                "native" => Some("native"),
                "com" => Some("com"),
                _ => continue,
            }
        } else {
            let major = |v: &str| v.split('.').next().unwrap_or("").to_string();
            let wanted = a("clientVersion");
            if !same(a("type"), "plugin")
                || !same(a("client"), client)
                || !(wanted.is_empty() || major(wanted) == major(version))
            {
                continue;
            }
            None
        };
        let path = a("path").to_string();
        let Some(file) = zip_entry(bytes, &path, MAX_FILE)? else {
            return Ok(None);
        };
        return Ok(Some(Component {
            bytes: file,
            target: if kind.is_some() { os } else { a("object") }.to_string(),
            path,
            kind,
        }));
    }
    Ok(None)
}

pub fn put(ex: &mut Execution, c: Component) -> Result<String, String> {
    let fail = |e: &bsl_vm::Exception| super::exc_text(e);
    let owner = ex
        .construct_by_name("УникальныйИдентификатор", &mut [])
        .map_err(|e| fail(&e))?;
    let owner_text = bsl_stdlib::values::uuid_bytes(&owner)
        .map(|b| bsl_stdlib::values::uuid_string(&b))
        .ok_or("no identifier")?;
    let address = ex
        .call_global(
            "ПоместитьВоВременноеХранилище",
            &mut [
                Arg::Val(bsl_stdlib::values::new_binary_data(c.bytes)),
                Arg::Val(owner),
            ],
        )
        .map_err(|e| fail(&e))?;
    let Value::String(address) = address else {
        return Err("the address of the temporary storage is not a string".to_string());
    };
    let mut out = format!("{}&{}&{}", address.to_string_lossy(), c.target, c.path);
    if let Some(k) = c.kind {
        out.push('&');
        out.push_str(k);
    }
    out.push('&');
    out.push_str(&owner_text);
    Ok(out)
}
