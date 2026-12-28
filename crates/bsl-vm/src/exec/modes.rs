use crate::{CallResult, Execution, HostError};

impl Execution {
    pub fn set_safe_mode(&mut self, enabled: bool) -> CallResult<()> {
        self.change_mode(enabled, true)
    }

    pub fn set_privileged_mode(&mut self, enabled: bool) -> CallResult<()> {
        self.change_mode(enabled, false)
    }

    pub fn set_separation_safe_mode(&mut self, key: &str, enabled: bool) -> CallResult<bool> {
        let frame = self
            .exec
            .frames
            .last_mut()
            .ok_or_else(|| super::internal("mode setter outside a BSL frame"))?;
        let at = frame.separation_safe.iter().position(|(k, _)| &**k == key);
        match (at, enabled) {
            (Some(i), true) => {
                if let Some((_, n)) = frame.separation_safe.get_mut(i) {
                    *n = n.saturating_add(1);
                }
            }
            (None, true) => frame.separation_safe.push((key.into(), 1)),
            (Some(i), false) => {
                let left = frame.separation_safe.get_mut(i).map(|(_, n)| {
                    *n -= 1;
                    *n
                });
                if left == Some(0) {
                    frame.separation_safe.swap_remove(i);
                }
            }
            (None, false) => return Ok(false),
        }
        Ok(true)
    }

    pub fn separation_safe_mode(&self, key: &str) -> bool {
        self.exec.frames.iter().any(|f| {
            f.separation_safe
                .iter()
                .any(|(k, n)| &**k == key && *n != 0)
        })
    }

    pub fn privileged<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let Some(frame) = self.exec.frames.last_mut() else {
            let before = std::mem::replace(&mut self.opts.privileged, true);
            let done = f(self);
            self.opts.privileged = before;
            return done;
        };
        frame.privileged_depth = frame.privileged_depth.saturating_add(1);
        let done = f(self);
        if let Some(frame) = self.exec.frames.last_mut() {
            frame.privileged_depth = frame.privileged_depth.saturating_sub(1);
        }
        done
    }

    fn change_mode(&mut self, enabled: bool, safe: bool) -> CallResult<()> {
        let frame = self
            .exec
            .frames
            .last_mut()
            .ok_or_else(|| super::internal("mode setter outside a BSL frame"))?;
        let depth = if safe {
            &mut frame.safe_depth
        } else {
            &mut frame.privileged_depth
        };
        if enabled {
            *depth = depth.saturating_add(1);
        } else {
            *depth = depth.checked_sub(1).ok_or_else(|| {
                HostError::key(if safe {
                    "backend:IDS_ERR_SAFENOTACTIVE"
                } else {
                    "backend:IDS_ERR_PRIVILEGEDNOTACTIVE"
                })
            })?;
        }
        Ok(())
    }
}
