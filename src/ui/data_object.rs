//! Stavka za `gio::ListStore` / `GtkListView`: drži proizvoljne Rust podatke i šalje signal
//! "changed" kad se podaci zamene. Red liste koji prikazuje stavku sluša taj signal i
//! osvežava svoje widgete — model ostaje isti objekat, pa ListView ne pravi red iznova.

use gtk::glib;
use gtk::glib::prelude::*;
use gtk::prelude::*;
use gtk::glib::subclass::prelude::*;
use std::any::Any;

mod imp {
    use super::*;
    use gtk::glib::subclass::Signal;
    use std::cell::RefCell;
    use std::sync::OnceLock;

    #[derive(Default)]
    pub struct DataObject {
        pub data: RefCell<Option<Box<dyn Any>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DataObject {
        const NAME: &'static str = "TorrenterDataObject";
        type Type = super::DataObject;
    }

    impl ObjectImpl for DataObject {
        fn signals() -> &'static [Signal] {
            static SIGNALS: OnceLock<Vec<Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| vec![Signal::builder("changed").build()])
        }
    }
}

glib::wrapper! {
    pub struct DataObject(ObjectSubclass<imp::DataObject>);
}

impl DataObject {
    pub fn new<T: 'static>(value: T) -> Self {
        let obj: Self = glib::Object::new();
        *obj.imp().data.borrow_mut() = Some(Box::new(value));
        obj
    }

    /// Čita podatke tipa `T` (panic ako je stavka napravljena sa drugim tipom).
    /// Closure ne sme da zove `set` na istoj stavci.
    pub fn with<T: 'static, R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let data = self.imp().data.borrow();
        let value = data
            .as_ref()
            .and_then(|d| d.downcast_ref::<T>())
            .expect("DataObject: pogrešan tip podataka");
        f(value)
    }

    /// Zamenjuje podatke i javlja redu koji ih prikazuje ("changed")
    pub fn set<T: 'static>(&self, value: T) {
        *self.imp().data.borrow_mut() = Some(Box::new(value));
        self.emit_by_name::<()>("changed", &[]);
    }

    /// Javlja redu da ponovo prikaže stavku iako se podaci nisu promenili (npr. zaglavlje sekcije)
    pub fn notify_changed(&self) {
        self.emit_by_name::<()>("changed", &[]);
    }

    pub fn connect_changed<F: Fn(&Self) + 'static>(&self, f: F) -> glib::SignalHandlerId {
        self.connect_local("changed", false, move |values| {
            if let Ok(obj) = values[0].get::<Self>() {
                f(&obj);
            }
            None
        })
    }
}

/// Vezuje red ListView-a (iz `SignalListItemFactory::connect_setup`) za stavku koju trenutno
/// prikazuje: `update` se poziva čim ListItem dobije stavku i pri svakom "changed" te stavke.
/// Kad ListView red ponovo iskoristi za drugu stavku, veza sa prethodnom se skida.
pub fn bind_list_item<F: Fn(&DataObject) + 'static>(item: &gtk::ListItem, update: F) {
    use std::cell::RefCell;
    use std::rc::Rc;

    let update = Rc::new(update);
    let handler: RefCell<Option<(DataObject, glib::SignalHandlerId)>> = RefCell::new(None);
    item.connect_item_notify(move |item| {
        if let Some((obj, id)) = handler.borrow_mut().take() {
            obj.disconnect(id);
        }
        let Some(obj) = item.item().and_downcast::<DataObject>() else {
            return;
        };
        update(&obj);
        let update = update.clone();
        let id = obj.connect_changed(move |obj| update(obj));
        *handler.borrow_mut() = Some((obj, id));
    });
}
