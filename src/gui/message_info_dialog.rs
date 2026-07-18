use crate::prelude::*;

use crate::backend::{Manager, Message};

glib::wrapper! {
    /// Dialog showing more information about the channel.
    pub struct MessageInfoDialog(ObjectSubclass<imp::MessageInfoDialog>)
        @extends adw::Dialog, gtk::Widget,
        @implements gtk::gio::ActionGroup, gtk::gio::ActionMap, gtk::Accessible, gtk::Buildable,
            gtk::ConstraintTarget;
}

impl MessageInfoDialog {
    pub fn new(message: &Message, manager: &Manager) -> Self {
        log::trace!("Initializing `MessageInfoDialog`");
        let s = Object::builder::<Self>()
            .property("message", message)
            .property("manager", manager)
            .build();
        s.imp().setup();
        s
    }
}

pub mod imp {
    use crate::prelude::*;

    use glib::subclass::InitializingObject;
    use gtk::CompositeTemplate;

    use crate::backend::{Manager, Message};

    #[derive(CompositeTemplate, Default, glib::Properties)]
    #[properties(wrapper_type = super::MessageInfoDialog)]
    #[template(resource = "/ui/message_info_dialog.ui")]
    pub struct MessageInfoDialog {
        #[property(get, set, construct_only, type = Message)]
        message: RefCell<Option<Message>>,
        #[property(get, set, construct_only, type = Manager)]
        manager: RefCell<Option<Manager>>,
    }

    #[gtk::template_callbacks]
    impl MessageInfoDialog {
        pub(super) fn setup(&self) {}
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageInfoDialog {
        const NAME: &'static str = "FlMessageInfoDialog";
        type Type = super::MessageInfoDialog;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            Self::bind_template(klass);
            Self::bind_template_callbacks(klass);
            Utility::bind_template_callbacks(klass);
        }

        fn instance_init(obj: &InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for MessageInfoDialog {}

    impl AdwDialogImpl for MessageInfoDialog {}
    impl WidgetImpl for MessageInfoDialog {}
}
