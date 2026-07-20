use crate::prelude::*;

glib::wrapper! {
    /// Message indicators, currently including the message timestamp.
    pub struct MessageIndicators(ObjectSubclass<imp::MessageIndicators>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl MessageIndicators {
    pub fn new(timestamp: String) -> Self {
        log::trace!("Initializing `MessageIndicators`");
        Object::builder::<Self>()
            .property("timestamp", timestamp)
            .build()
    }
}

mod imp {
    use crate::prelude::*;
    use gtk::CompositeTemplate;

    #[derive(Default, CompositeTemplate, glib::Properties)]
    #[properties(wrapper_type = super::MessageIndicators)]
    #[template(resource = "/ui/components/indicators.ui")]
    pub struct MessageIndicators {
        #[property(get, set)]
        pub(super) timestamp: RefCell<String>,
        #[property(get, set)]
        pub(super) edited: Cell<bool>,
        //TODO: Implement sending state
        //#[template_child]
        //pub(super) sending_state_icon: TemplateChild<gtk::Image>,
    }

    #[gtk::template_callbacks]
    impl MessageIndicators {
        #[template_callback]
        pub fn handle_edited_clicked(&self) {
            let obj = self.obj();
            println!("EDITED clicked 1");
            obj.emit_by_name::<()>("edited-clicked", &[]);
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for MessageIndicators {
        const NAME: &'static str = "FlMessageIndicators";
        type Type = super::MessageIndicators;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.bind_template_callbacks();
            klass.set_css_name("messageindicators");
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for MessageIndicators {
        fn constructed(&self) {
            self.parent_constructed();
        }

        fn signals() -> &'static [Signal] {
            static SIGNALS: Lazy<Vec<Signal>> =
                Lazy::new(|| -> Vec<Signal> { vec![Signal::builder("edited-clicked").build()] });
            SIGNALS.as_ref()
        }

        fn dispose(&self) {
            let mut child = self.obj().first_child();
            while let Some(child_) = child {
                child = child_.next_sibling();
                child_.unparent();
            }
        }
    }

    impl WidgetImpl for MessageIndicators {}
}
