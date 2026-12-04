use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::{Rc, Weak};

#[derive(Default)]
pub struct Watch(Cell<Option<Weak<Cell<bool>>>>);

impl Watch {
    #[inline]
    pub fn touch(&self) {
        if let Some(flag) = self.0.take()
            && let Some(live) = flag.upgrade()
        {
            live.set(true);
            self.0.set(Some(flag));
        }
    }

    pub(crate) fn mark(&self, flag: &Rc<Cell<bool>>) -> bool {
        let current = self.0.take();
        let (result, keep) = match current {
            Some(old) if old.strong_count() > 0 && !Weak::ptr_eq(&old, &Rc::downgrade(flag)) => {
                (false, old)
            }
            _ => (true, Rc::downgrade(flag)),
        };
        self.0.set(Some(keep));
        result
    }
}

#[derive(Default)]
pub struct WatchedCell<T> {
    watch: Watch,
    cell: RefCell<T>,
}

impl<T> WatchedCell<T> {
    pub fn new(value: T) -> Self {
        Self {
            watch: Watch::default(),
            cell: RefCell::new(value),
        }
    }

    #[inline]
    pub fn borrow(&self) -> Ref<'_, T> {
        self.cell.borrow()
    }

    #[inline]
    pub fn borrow_mut(&self) -> RefMut<'_, T> {
        self.watch.touch();
        self.cell.borrow_mut()
    }

    #[inline]
    pub fn try_borrow_mut(&self) -> Result<RefMut<'_, T>, std::cell::BorrowMutError> {
        self.watch.touch();
        self.cell.try_borrow_mut()
    }

    #[inline]
    pub fn try_borrow(&self) -> Result<Ref<'_, T>, std::cell::BorrowError> {
        self.cell.try_borrow()
    }

    #[inline]
    pub fn get_mut(&mut self) -> &mut T {
        self.cell.get_mut()
    }

    pub fn into_inner(self) -> T {
        self.cell.into_inner()
    }

    pub fn watch(&self) -> &Watch {
        &self.watch
    }
}
