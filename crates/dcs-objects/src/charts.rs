use bsl_vm::{ObjRef, Value};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

#[derive(Clone, Debug, Default)]
pub struct ChartScales {
    pub points: Option<String>,
    pub values: Option<String>,
    pub spline: Option<String>,
    pub marker: Option<String>,
    pub trendlines: Option<String>,
    pub series_color: Option<String>,
    pub series_colors: Vec<String>,
    pub palette: Option<String>,
    pub values_title: Option<String>,
}

type Entry = (Weak<dyn bsl_vm::HostObject>, ChartScales);

thread_local! {
    static SCALES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn remember(chart: &Value, scales: ChartScales) {
    let Value::Object(o) = chart else { return };
    let w: Weak<dyn bsl_vm::HostObject> = Rc::downgrade(o);
    SCALES.with(|s| {
        let mut s = s.borrow_mut();
        s.retain(|(w, _)| {
            w.strong_count() > 0 && !w.upgrade().is_some_and(|x: ObjRef| Rc::ptr_eq(&x, o))
        });
        s.push((w, scales));
    });
}

pub fn chart_scales(v: &Value) -> Option<ChartScales> {
    let Value::Object(o) = v else { return None };
    SCALES.with(|s| {
        s.borrow()
            .iter()
            .find(|(w, _)| w.upgrade().is_some_and(|x: ObjRef| Rc::ptr_eq(&x, o)))
            .map(|(_, sc)| sc.clone())
    })
}
