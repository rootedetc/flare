use chrono::{DateTime, Duration, NaiveTime, Utc};
use fmanager::SignalClient;
use ftypes::{
    AccountId, Contact, ContactId, DeviceId, DeviceInfo, MessageId, MessageSubId, Quote, QuoteKind,
    ReactionMessage, RichMessage, Thread, ThreadId, Timer,
};
use futures::Stream;
use gtk::gdk::Texture;
use std::{ops::RangeBounds, path::Path};
use uuid::Uuid;

fn threads() -> Vec<Thread> {
    vec![
        main_thread(),
        fun_thread_1(),
        fun_thread_2(),
        fun_thread_3(),
    ]
}

fn main_thread() -> Thread {
    Thread::Group(ftypes::Group {
        id: ftypes::GroupId([0; 32]),
        name: "Flare".to_string(),
        description: Some("For screenshots".to_string()),
        announcement_only: false,
        disappearing_messages_timer: ftypes::Timer::Off,
        members: vec![],
        pending_members: vec![],
        requesting_members: vec![],
        invite_link_password: vec![],
        access_control: None,
        secrets: ftypes::GroupSecrets {
            master_key: [0; 32],
            revision: 0,
        },
    })
}

fn fun_thread_1() -> Thread {
    Thread::Contact(fun_contact_1())
}

fn fun_thread_2() -> Thread {
    Thread::Contact(fun_contact_2())
}

fn fun_thread_3() -> Thread {
    Thread::Contact(fun_contact_3())
}

fn contacts() -> Vec<Contact> {
    vec![
        developer(),
        main_thread_contact_1(),
        main_thread_contact_2(),
        main_thread_contact_3(),
        fun_contact_1(),
        fun_contact_2(),
        fun_contact_3(),
    ]
}

fn developer() -> Contact {
    ftypes::Contact {
        id: ContactId {
            account_id: AccountId::from_raw(Uuid::from_u128(0)),
            in_group: Some(main_thread().group().expect("Main thread to be a group").id),
        },
        phone_number: None,
        username: Some("Developer".to_string()),
        email: None,
        is_blocked: false,
        given_name: None,
        family_name: None,
        about: None,
        about_emoji: None,
        disappearing_messages_timer: Timer::Off,
        group_member_data: None,
        secrets: ftypes::ContactSecrets { profile_key: None },
    }
}

fn main_thread_contact_1() -> Contact {
    ftypes::Contact {
        id: ContactId {
            account_id: AccountId::from_raw(Uuid::from_u128(1)),
            in_group: Some(main_thread().group().expect("Main thread to be a group").id),
        },
        phone_number: None,
        username: Some("Test1".to_string()),
        email: None,
        is_blocked: false,
        given_name: None,
        family_name: None,
        about: None,
        about_emoji: None,
        disappearing_messages_timer: Timer::Off,
        group_member_data: None,
        secrets: ftypes::ContactSecrets { profile_key: None },
    }
}

fn main_thread_contact_2() -> Contact {
    ftypes::Contact {
        id: ContactId {
            account_id: AccountId::from_raw(Uuid::from_u128(2)),
            in_group: Some(main_thread().group().expect("Main thread to be a group").id),
        },
        phone_number: None,
        username: Some("Test2".to_string()),
        email: None,
        is_blocked: false,
        given_name: None,
        family_name: None,
        about: None,
        about_emoji: None,
        disappearing_messages_timer: Timer::Off,
        group_member_data: None,
        secrets: ftypes::ContactSecrets { profile_key: None },
    }
}

fn main_thread_contact_3() -> Contact {
    ftypes::Contact {
        id: ContactId {
            account_id: AccountId::from_raw(Uuid::from_u128(3)),
            in_group: Some(main_thread().group().expect("Main thread to be a group").id),
        },
        phone_number: None,
        username: Some("Test3".to_string()),
        email: None,
        is_blocked: false,
        given_name: None,
        family_name: None,
        about: None,
        about_emoji: None,
        disappearing_messages_timer: Timer::Off,
        group_member_data: None,
        secrets: ftypes::ContactSecrets { profile_key: None },
    }
}

fn fun_contact_1() -> Contact {
    ftypes::Contact {
        id: ContactId {
            account_id: AccountId::from_raw(Uuid::from_u128(4)),
            in_group: None,
        },
        phone_number: None,
        username: Some("Fun1".to_string()),
        email: None,
        is_blocked: false,
        given_name: None,
        family_name: None,
        about: None,
        about_emoji: None,
        disappearing_messages_timer: Timer::Off,
        group_member_data: None,
        secrets: ftypes::ContactSecrets { profile_key: None },
    }
}

fn fun_contact_2() -> Contact {
    ftypes::Contact {
        id: ContactId {
            account_id: AccountId::from_raw(Uuid::from_u128(5)),
            in_group: None,
        },
        phone_number: None,
        username: Some("Fun2".to_string()),
        email: None,
        is_blocked: false,
        given_name: None,
        family_name: None,
        about: None,
        about_emoji: None,
        disappearing_messages_timer: Timer::Off,
        group_member_data: None,
        secrets: ftypes::ContactSecrets { profile_key: None },
    }
}

fn fun_contact_3() -> Contact {
    ftypes::Contact {
        id: ContactId {
            account_id: AccountId::from_raw(Uuid::from_u128(6)),
            in_group: None,
        },
        phone_number: None,
        username: Some("Fun3".to_string()),
        email: None,
        is_blocked: false,
        given_name: None,
        family_name: None,
        about: None,
        about_emoji: None,
        disappearing_messages_timer: Timer::Off,
        group_member_data: None,
        secrets: ftypes::ContactSecrets { profile_key: None },
    }
}

#[derive(Default)]
struct ConstructMessageAdditional {
    reactions: Vec<(AccountId, &'static str)>,
    quote: Option<MessageId>,
}

fn construct_message<S: AsRef<str>>(
    thread: ThreadId,
    sender: AccountId,
    offset: Duration,
    body: S,
    additional: ConstructMessageAdditional,
) -> RichMessage {
    let base = chrono::Utc::now()
        .with_time(NaiveTime::from_hms_milli_opt(10, 0, 0, 0).expect("Naive time"))
        .single()
        .expect("Single base");

    ftypes::RichMessage {
        id: MessageId {
            sender,
            timestamp: base + offset,
            sub_id: ftypes::MessageSubId::Primary,
        },
        thread,
        metadata: ftypes::MessageMetadata {
            needs_receipt: false,
            unidentified_sender: false,
            was_plaintext: false,
            server_guid: None,
            sender_device_id: DeviceId::try_from(1).expect("Device id"),
        },
        content: ftypes::RichMessageContent {
            inner: ftypes::MainMessageContent::Text(ftypes::TextMessage {
                body: Some(body.as_ref().to_string()),
                attachments: vec![],
                quote: additional.quote.map(|q| Quote {
                    quoted_message: q,
                    body: None,
                    attachments: vec![],
                    body_ranges: vec![],
                    kind: QuoteKind::Normal,
                }),
                body_ranges: vec![],
                previews: vec![],
                contacts: vec![],
                is_view_once: false,
            }),
            reactions: additional
                .reactions
                .iter()
                .map(|r| ftypes::Message {
                    id: MessageId {
                        sender: r.0,
                        timestamp: base + offset,
                        sub_id: MessageSubId::Primary,
                    },
                    thread,
                    metadata: ftypes::MessageMetadata {
                        needs_receipt: false,
                        unidentified_sender: false,
                        was_plaintext: false,
                        server_guid: None,
                        sender_device_id: DeviceId::try_from(1).expect("Device id"),
                    },
                    content: ReactionMessage {
                        reaction_to_message: MessageId {
                            sender,
                            timestamp: base + offset,
                            sub_id: ftypes::MessageSubId::Primary,
                        },
                        emoji: r.1.to_string(),
                        operation: ftypes::ReactionOperation::Add,
                    },
                })
                .collect(),
            receipts: vec![],
            deletion: None,
            edits: vec![],
            vote: vec![],
            terminate_poll: None,
        },
    }
}

fn messages() -> Vec<RichMessage> {
    let announcement = construct_message(
        main_thread().id(),
        developer().id.account_id,
        Duration::minutes(1),
        "Test Message",
        ConstructMessageAdditional {
            reactions: vec![
                (main_thread_contact_1().id.account_id, "🎉"),
                (main_thread_contact_2().id.account_id, "❤️"),
                (main_thread_contact_3().id.account_id, "🚀"),
            ],
            ..Default::default()
        },
    );
    let announcement_id = announcement.id;
    vec![
        // Main thread
        announcement,
        construct_message(
            main_thread().id(),
            main_thread_contact_1().id.account_id,
            Duration::minutes(2),
            "Noice",
            Default::default(),
        ),
        construct_message(
            main_thread().id(),
            main_thread_contact_2().id.account_id,
            Duration::minutes(3),
            "Reply",
            ConstructMessageAdditional {
                quote: Some(announcement_id),
                ..Default::default()
            },
        ),
        // Fun
        construct_message(
            fun_thread_1().id(),
            fun_contact_1().id.account_id,
            Duration::minutes(-10),
            "Fun1",
            Default::default(),
        ),
        construct_message(
            fun_thread_2().id(),
            fun_contact_2().id.account_id,
            Duration::minutes(-20),
            "Fun2",
            Default::default(),
        ),
        construct_message(
            fun_thread_3().id(),
            fun_contact_3().id.account_id,
            Duration::minutes(-30),
            "Fun3",
            Default::default(),
        ),
    ]
}

impl super::Manager {
    pub async fn init<P: AsRef<Path>>(&self, _p: &P) -> Result<(), crate::ApplicationError> {
        log::trace!("Init manager for screenshots");

        self.queue_empty().await;

        Ok(())
    }

    pub(super) fn account_id(&self) -> AccountId {
        developer().id.account_id
    }

    pub fn is_primary(&self) -> bool {
        false
    }

    pub(super) async fn message_inner(
        &self,
        id: MessageId,
    ) -> Result<Option<ftypes::RichMessage>, ftypes::Error> {
        Ok(messages().into_iter().find(|m| m.id == id))
    }

    pub(super) async fn messages_inner(
        &self,
        thread: ThreadId,
        range: impl RangeBounds<DateTime<Utc>>,
    ) -> Result<impl Stream<Item = Result<ftypes::RichMessage, ftypes::Error>>, ftypes::Error> {
        Ok(futures::stream::iter(
            messages()
                .into_iter()
                .filter(|m| m.thread == thread && range.contains(&m.id.timestamp))
                .map(Ok)
                .rev()
                .collect::<Vec<_>>(),
        ))
    }

    pub(super) async fn channels(&self) -> Result<Vec<ftypes::Thread>, ftypes::Error> {
        Ok(threads())
    }

    pub async fn devices(&self) -> Result<Vec<DeviceInfo>, ftypes::Error> {
        todo!()
    }

    pub(super) async fn thread_avatar(
        &self,
        thread: &Thread,
    ) -> Result<Option<Texture>, ftypes::Error> {
        if thread.id() == main_thread().id() {
            Ok(Some(Texture::from_resource("/icon.svg")))
        } else {
            Ok(None)
        }
    }

    pub(super) async fn contact_avatar(
        &self,
        _contact: &Contact,
    ) -> Result<Option<Texture>, ftypes::Error> {
        Ok(None)
    }

    pub(super) async fn contact_from_id_inner(
        &self,
        id: ContactId,
    ) -> Result<Option<ftypes::Contact>, ftypes::Error> {
        Ok(contacts().into_iter().find(|c| c.id == id))
    }
}
