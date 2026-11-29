use super::Facts;

pub fn facts() -> Facts {
    let (physical, available) = crate::discovery::host::memory();
    let discovery = crate::discovery::discover();
    Facts {
        physical,
        available,
        external: discovery.bounds.iter().map(|bound| bound.bytes).min(),
        external_visibility: discovery.visibility,
    }
}
