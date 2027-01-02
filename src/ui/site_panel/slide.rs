//! Holder of the panel. While the panel slides in or out it keeps its full width and only the
//! part that fits is seen, so the page is not laid out again in every frame. The right edge stays
//! at the edge of the window: the panel comes out from behind the list.

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::Cell;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Slide {
        /// Width of the panel while it moves; 0 = it stands still and takes all the room
        pub(super) full: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Slide {
        const NAME: &'static str = "TorrenterSlide";
        type Type = super::Slide;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Slide {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Slide {
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let moving = self.full.get() > 0;
            let Some(child) = self.obj().first_child() else { return (0, 0, -1, -1) };
            if moving && orientation == gtk::Orientation::Horizontal {
                return (0, 0, -1, -1);
            }
            let for_size = if moving { self.full.get() } else { for_size };
            let (min, natural, _, _) = child.measure(orientation, for_size);
            (min, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let Some(child) = self.obj().first_child() else { return };
            let full = if self.full.get() > 0 { self.full.get() } else { width };
            let move_by = gtk::gsk::Transform::new().translate(&gtk::graphene::Point::new((width - full) as f32, 0.0));
            child.allocate(full, height, -1, Some(move_by));
        }
    }
}

glib::wrapper! {
    pub struct Slide(ObjectSubclass<imp::Slide>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Slide {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let slide: Self = glib::Object::builder().property("overflow", gtk::Overflow::Hidden).build();
        child.set_parent(&slide);
        slide
    }

    /// The panel is about to move and is this wide
    pub fn hold(&self, full: i32) {
        self.imp().full.set(full);
        self.queue_resize();
    }

    /// The panel arrived
    pub fn release(&self) {
        self.hold(0);
    }
}
