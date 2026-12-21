use std::collections::HashMap;
use std::rc::Rc;

use app_base::format::Zone;
use app_ui_kit::render::elements::emoji_text;
use chrono::{DateTime, Local, NaiveDate, Utc};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use store::ReminderRecord;
use teams_core::SavedMessage;

use super::avatar::person_avatar;
use super::message_actions::{Action, RemindAction, remind_entries};
use super::scroll_edge::with_top_edge;
use super::widgets::icon;
use crate::activity::{ActivityCenter, Entry, Kind};
use crate::i18n::{tr, tr_with};
use crate::reminders::{ReminderFilter, ReminderStatus};
use store::Sidebar;

use crate::app_state::{AppEvent, AppState, QuickView, selection_for, selection_title};
use crate::format;
use crate::local_previews::LocalPreview;
use crate::theme;

const QUICK_VIEW_SCROLL_DIVIDER: &str = "shell/islands/main/quick-view-divider-scroll";
const HEADER_HEIGHT: f32 = 60.;
const HEADER_PADDING: f32 = 20.;
const AVATAR_SIZE: f32 = 32.;
const BUTTON_SIZE: f32 = 24.;
const PREVIEW_LINES: usize = 2;
const LIST_MAX_WIDTH: f32 = 860.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickRow {
    pub conversation_id: String,
    pub message_id: Option<String>,
    pub author_id: Option<String>,
    pub author: String,
    pub place: String,
    pub time: String,
    pub preview: String,
    pub saved: Option<SavedMessage>,
    /// A reminder row, with where the reminder stands and when it is due.
    pub reminder: Option<(ReminderStatus, DateTime<Utc>)>,
}

fn place_of(sidebar: &Sidebar, conversation_id: &str) -> Option<String> {
    selection_for(sidebar, conversation_id).map(|selection| selection_title(sidebar, &selection))
}

fn time_label(time: DateTime<Utc>, today: NaiveDate, offset: Zone) -> String {
    format::list_time_label(time, today, offset)
}

pub fn mention_rows(
    entries: &[Entry],
    sidebar: &Sidebar,
    today: NaiveDate,
    offset: Zone,
) -> Vec<QuickRow> {
    let mut mentions: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.kind == Kind::Mention)
        .collect();
    mentions.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
    mentions
        .into_iter()
        .map(|entry| {
            let actor = entry.actors.first();
            QuickRow {
                conversation_id: entry.conversation_id.clone(),
                message_id: Some(entry.message_id.clone()).filter(|id| !id.is_empty()),
                author_id: actor.and_then(|actor| actor.user_id.clone()),
                author: actor
                    .map(|actor| actor.name.clone())
                    .unwrap_or_else(|| tr("quick_view.unknown_author")),
                place: place_of(sidebar, &entry.conversation_id)
                    .or_else(|| entry.source_label.clone())
                    .unwrap_or_default(),
                time: time_label(entry.updated_at, today, offset),
                preview: entry.preview.clone(),
                saved: None,
                reminder: None,
            }
        })
        .collect()
}

pub fn draft_rows(previews: &HashMap<String, LocalPreview>, sidebar: &Sidebar) -> Vec<QuickRow> {
    let mut rows: Vec<QuickRow> = previews
        .iter()
        .filter_map(|(conversation_id, preview)| {
            let LocalPreview::Draft(text) = preview else {
                return None;
            };
            let place = place_of(sidebar, conversation_id)?;
            Some(QuickRow {
                conversation_id: conversation_id.clone(),
                message_id: None,
                author_id: None,
                author: place.clone(),
                place: String::new(),
                time: String::new(),
                preview: text.clone(),
                saved: None,
                reminder: None,
            })
        })
        .collect();
    rows.sort_by_cached_key(|row| store::name_sort_key(&row.author));
    rows
}

pub fn saved_rows(
    items: &[SavedMessage],
    sidebar: &Sidebar,
    today: NaiveDate,
    offset: Zone,
) -> Vec<QuickRow> {
    items
        .iter()
        .map(|item| QuickRow {
            conversation_id: item.conversation_id.clone(),
            message_id: Some(item.message_id.clone()),
            author_id: item.author_id.clone(),
            author: item
                .author_name
                .clone()
                .unwrap_or_else(|| tr("quick_view.unknown_author")),
            place: place_of(sidebar, &item.conversation_id)
                .or_else(|| item.topic.clone())
                .unwrap_or_default(),
            time: time_label(item.saved_at, today, offset),
            preview: item.preview.clone(),
            saved: Some(item.clone()),
            reminder: None,
        })
        .collect()
}

/// Teams' Reminders view: due reminders first, then upcoming ones, each soonest first, then
/// completed ones, narrowed to the statuses the filter chips have on.
pub fn reminder_rows(
    items: &[ReminderRecord],
    sidebar: &Sidebar,
    filter: ReminderFilter,
    now: DateTime<Local>,
) -> Vec<QuickRow> {
    let utc_now = now.with_timezone(&Utc);
    let mut rows: Vec<QuickRow> = items
        .iter()
        .filter_map(|item| {
            let status = ReminderStatus::of(item, utc_now);
            filter.shows(status).then(|| QuickRow {
                conversation_id: item.conversation_id.clone(),
                message_id: Some(item.message_id.clone()),
                author_id: item.author_id.clone(),
                author: item
                    .author_name
                    .clone()
                    .unwrap_or_else(|| tr("quick_view.unknown_author")),
                place: place_of(sidebar, &item.conversation_id).unwrap_or_default(),
                time: reminder_time_label(status, item.remind_at, now),
                preview: item.preview.clone(),
                saved: None,
                reminder: Some((status, item.remind_at)),
            })
        })
        .collect();
    rows.sort_by_key(|row| row.reminder.map(|(status, _)| status));
    rows
}

/// Teams: "Due 10:30 AM" on a due reminder, the date ("12/22") on a later one; a time of
/// today shows as the clock.
fn reminder_time_label(status: ReminderStatus, at: DateTime<Utc>, now: DateTime<Local>) -> String {
    let local = at.with_timezone(&Local);
    let when = if local.date_naive() == now.date_naive() {
        format::clock_label(&local)
    } else {
        format::day_month_label(local.date_naive())
    };
    match status {
        ReminderStatus::Due => tr_with("quick_view.reminder_due", &[("time", &when)]),
        ReminderStatus::Upcoming => when,
        ReminderStatus::Completed => tr("quick_view.completed"),
    }
}

pub enum QuickViewEvent {
    Open {
        conversation_id: String,
        message_id: Option<String>,
    },
}

pub struct QuickViewPane {
    app: Entity<AppState>,
    activity: Entity<ActivityCenter>,
    scroll: ScrollHandle,
    reminder_filter: ReminderFilter,
    _observations: [Subscription; 2],
}

impl EventEmitter<QuickViewEvent> for QuickViewPane {}

fn quick_event(event: &AppEvent) -> bool {
    matches!(
        event,
        AppEvent::Saved
            | AppEvent::Reminders
            | AppEvent::LocalPreviews
            | AppEvent::Sidebar
            | AppEvent::Directory
            | AppEvent::Messages(_)
            | AppEvent::Selection
            | AppEvent::Activity
            | AppEvent::Refresh
    )
}

impl QuickViewPane {
    pub fn new(
        app: Entity<AppState>,
        activity: Entity<ActivityCenter>,
        cx: &mut Context<Self>,
    ) -> Self {
        let observations = [
            cx.subscribe(&app, |_, _, event: &AppEvent, cx| {
                if quick_event(event) {
                    cx.notify();
                }
            }),
            cx.observe(&activity, |_, _, cx| cx.notify()),
        ];
        QuickViewPane {
            app,
            activity,
            scroll: ScrollHandle::new(),
            reminder_filter: ReminderFilter::default(),
            _observations: observations,
        }
    }

    fn rows(&self, view: QuickView, cx: &App) -> Vec<QuickRow> {
        let state = self.app.read(cx);
        let offset = Zone::Local;
        let today = Local::now().date_naive();
        match view {
            QuickView::Mentions => mention_rows(
                self.activity.read(cx).feed().entries(),
                &state.sidebar,
                today,
                offset,
            ),
            QuickView::Drafts => draft_rows(&state.local_previews, &state.sidebar),
            QuickView::Saved => saved_rows(state.saved.items(), &state.sidebar, today, offset),
            QuickView::Reminders => reminder_rows(
                state.reminders.items(),
                &state.sidebar,
                self.reminder_filter,
                Local::now(),
            ),
        }
    }

    fn header(&self, view: QuickView, count: usize) -> Div {
        h_flex()
            .h(px(HEADER_HEIGHT))
            .flex_none()
            .px(px(HEADER_PADDING))
            .gap(px(8.))
            .items_center()
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::text())
                    .child(view.title()),
            )
            .when(count > 0, |header| {
                header.child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme::text_muted())
                        .child(count.to_string()),
                )
            })
    }

    fn row(&self, row: &QuickRow, index: usize, cx: &Context<Self>) -> AnyElement {
        let app = self.app.clone();
        let group = SharedString::from(format!("quick-row-group-{index}"));
        let (conversation_id, message_id) = (row.conversation_id.clone(), row.message_id.clone());
        let unsave = row.saved.clone().map(|item| {
            div()
                .id(ElementId::Name(format!("quick-unsave-{index}").into()))
                .absolute()
                .right(px(8.))
                .top(px(8.))
                .size(px(BUTTON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .invisible()
                .group_hover(group.clone(), |button| button.visible())
                .hover(|button| button.bg(theme::popup_hover()))
                .child(icon(IconName::BookmarkOff, 14., theme::text_muted()))
                .tooltip(|window, cx| Tooltip::new(tr("quick_view.unsave")).build(window, cx))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let entry = item.clone();
                    app.update(cx, |state, cx| state.set_saved(entry, false, cx));
                })
        });
        let reminder_actions = row
            .reminder
            .map(|(status, at)| self.reminder_actions(row, status, at, &group, cx));
        let reminder = row.reminder;
        let directory = &self.app.read(cx).directory;
        h_flex()
            .id(ElementId::Name(format!("quick-row-{index}").into()))
            .group(group.clone())
            .relative()
            .w_full()
            .p(px(12.))
            .gap(px(12.))
            .items_start()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|row| row.bg(theme::row_hover()))
            .child(div().flex_none().size(px(AVATAR_SIZE)).child(person_avatar(
                directory,
                row.author_id.as_deref(),
                &row.author,
                AVATAR_SIZE,
            )))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_baseline()
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::text())
                                    .child(row.author.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(theme::text_muted())
                                    .child(row.place.clone()),
                            )
                            .child(match reminder {
                                Some((status, _)) => {
                                    reminder_chip(status, row.time.clone(), &group)
                                }
                                None => div()
                                    .flex_none()
                                    .pr(px(BUTTON_SIZE + 8.))
                                    .text_size(px(12.))
                                    .text_color(theme::text_muted())
                                    .child(row.time.clone()),
                            }),
                    )
                    .child(
                        div()
                            .line_clamp(PREVIEW_LINES)
                            .text_ellipsis()
                            .text_size(px(14.))
                            .line_height(relative(1.4))
                            .text_color(theme::text_soft())
                            .child(emoji_text(row.preview.clone())),
                    ),
            )
            .children(unsave)
            .children(reminder_actions)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(QuickViewEvent::Open {
                    conversation_id: conversation_id.clone(),
                    message_id: message_id.clone(),
                });
            }))
            .into_any_element()
    }
}

/// Teams' due chip: an alarm and "Due 10:30 AM" in the accent colour, the date in grey on a
/// later reminder. The row's hover actions take its place.
fn reminder_chip(status: ReminderStatus, text: String, group: &SharedString) -> Div {
    let (glyph, background, foreground) = match status {
        ReminderStatus::Due => (IconName::AlarmClock, theme::accent(), theme::on_accent()),
        ReminderStatus::Upcoming => (
            IconName::AlarmClock,
            theme::popup_hover(),
            theme::text_soft(),
        ),
        ReminderStatus::Completed => (IconName::Check, theme::popup_hover(), theme::text_muted()),
    };
    h_flex()
        .flex_none()
        .h(px(20.))
        .px(px(6.))
        .gap(px(4.))
        .items_center()
        .rounded(px(4.))
        .bg(background)
        .text_size(px(12.))
        .text_color(foreground)
        .group_hover(group.clone(), |chip| chip.invisible())
        .child(icon(glyph, 12., foreground))
        .child(text)
}

impl QuickViewPane {
    /// Teams' Due, Upcoming and Completed chips above the Reminders list.
    fn reminder_filters(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .flex_none()
            .px(px(HEADER_PADDING))
            .pb(px(12.))
            .gap(px(8.))
            .children(ReminderStatus::ALL.into_iter().map(|status| {
                let on = self.reminder_filter.is_on(status);
                div()
                    .id(ElementId::Name(
                        format!("reminder-filter-{status:?}").into(),
                    ))
                    .h(px(28.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(on, |chip| {
                        chip.bg(theme::accent()).text_color(theme::on_accent())
                    })
                    .when(!on, |chip| {
                        chip.bg(theme::popup_hover())
                            .text_color(theme::text_soft())
                            .hover(|chip| chip.bg(theme::border_strong()))
                    })
                    .child(status.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.reminder_filter.toggle(status);
                        cx.notify();
                    }))
            }))
    }

    /// Teams' hover actions on a reminder: Mark as completed, and a menu with Edit reminder,
    /// Remove reminder, Save this message and Go to conversation.
    fn reminder_actions(
        &self,
        row: &QuickRow,
        status: ReminderStatus,
        at: DateTime<Utc>,
        group: &SharedString,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let conversation_id = row.conversation_id.clone();
        let message_id = row.message_id.clone().unwrap_or_default();
        // Ids follow the message, so an open menu stays on its row when the list re-sorts.
        let id = |prefix: &str| ElementId::Name(format!("{prefix}-{message_id}").into());
        let saved = self.app.read(cx).is_saved(&conversation_id, &message_id);
        let complete = (status != ReminderStatus::Completed).then(|| {
            let (app, conversation_id, message_id) = (
                self.app.clone(),
                conversation_id.clone(),
                message_id.clone(),
            );
            div()
                .id(id("quick-complete"))
                .size(px(BUTTON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|button| button.bg(theme::popup_hover()))
                .child(icon(IconName::CircleCheck, 14., theme::text_muted()))
                .tooltip(|window, cx| Tooltip::new(tr("quick_view.complete")).build(window, cx))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    app.update(cx, |state, cx| {
                        state.complete_reminder(&conversation_id, &message_id, cx)
                    });
                })
        });
        let remind: RemindAction = {
            let (app, conversation_id, message_id) = (
                self.app.clone(),
                conversation_id.clone(),
                message_id.clone(),
            );
            Rc::new(move |remind_at, _, cx| {
                app.update(cx, |state, cx| {
                    state.set_reminder(&conversation_id, &message_id, remind_at, cx)
                });
            })
        };
        let remove: Action = {
            let (app, conversation_id, message_id) = (
                self.app.clone(),
                conversation_id.clone(),
                message_id.clone(),
            );
            Rc::new(move |_, cx| {
                app.update(cx, |state, cx| {
                    state.remove_reminder(&conversation_id, &message_id, cx)
                });
            })
        };
        let save: Action = {
            let (app, conversation_id, message_id) = (
                self.app.clone(),
                conversation_id.clone(),
                message_id.clone(),
            );
            Rc::new(move |_, cx| {
                app.update(cx, |state, cx| {
                    state.toggle_reminder_saved(&conversation_id, &message_id, cx)
                });
            })
        };
        let open: Action = {
            let pane = cx.entity().downgrade();
            let message_id = Some(message_id.clone());
            Rc::new(move |_, cx| {
                pane.update(cx, |_, cx| {
                    cx.emit(QuickViewEvent::Open {
                        conversation_id: conversation_id.clone(),
                        message_id: message_id.clone(),
                    })
                })
                .ok();
            })
        };
        let more = Button::new(id("quick-more"))
            .ghost()
            .small()
            .icon(IconName::Ellipsis)
            .tooltip(tr("quick_view.more"))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |popup, window, cx| {
                let (remind, remove, save, open) =
                    (remind.clone(), remove.clone(), save.clone(), open.clone());
                popup
                    .submenu_with_icon(
                        Some(IconName::AlarmClock.into()),
                        tr("message_menu.edit_reminder"),
                        window,
                        cx,
                        move |submenu, _, _| remind_entries(submenu, &remind, None, Some(at)),
                    )
                    .item(
                        PopupMenuItem::new(tr("message_menu.remove_reminder"))
                            .icon(IconName::Trash)
                            .on_click(move |_, window, cx| remove(window, cx)),
                    )
                    .item(if saved {
                        PopupMenuItem::new(tr("message_menu.unsave"))
                            .icon(IconName::BookmarkOff)
                            .on_click(move |_, window, cx| save(window, cx))
                    } else {
                        PopupMenuItem::new(tr("message_menu.save"))
                            .icon(IconName::Bookmark)
                            .on_click(move |_, window, cx| save(window, cx))
                    })
                    .item(
                        PopupMenuItem::new(tr("quick_view.go_to_conversation"))
                            .icon(IconName::MessageSquare)
                            .on_click(move |_, window, cx| open(window, cx)),
                    )
            });
        h_flex()
            .id(id("quick-reminder-actions"))
            .absolute()
            .right(px(8.))
            .top(px(8.))
            .gap(px(2.))
            .items_center()
            .invisible()
            .group_hover(group.clone(), |actions| actions.visible())
            .children(complete)
            .child(more)
            .on_click(|_, _, cx| cx.stop_propagation())
    }
}

impl Render for QuickViewPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.app.read(cx).quick_view.unwrap_or(QuickView::Saved);
        let rows = self.rows(view, cx);
        let mut list: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| self.row(row, index, cx))
            .collect();
        if list.is_empty() {
            list.push(
                div()
                    .py(px(32.))
                    .px(px(24.))
                    .flex()
                    .justify_center()
                    .text_center()
                    .text_size(px(13.))
                    .text_color(theme::text_muted())
                    .child(view.empty_text())
                    .into_any_element(),
            );
        }
        v_flex()
            .debug_selector(|| "shell/islands/main".into())
            .flex_1()
            .w_full()
            .min_w_0()
            .h_full()
            .rounded(px(10.))
            .bg(theme::surface())
            .overflow_hidden()
            .child(self.header(view, rows.len()))
            .when(view == QuickView::Reminders, |pane| {
                pane.child(self.reminder_filters(cx))
            })
            .child(div().w_full().h(px(1.)).flex_none().bg(theme::border()))
            .child(with_top_edge(
                v_flex()
                    .id("quick-view-list")
                    .flex_1()
                    .min_h_0()
                    .px(px(HEADER_PADDING - 12.))
                    .py(px(8.))
                    .overflow_y_scrollbar()
                    .track_scroll(&self.scroll)
                    .child(v_flex().w_full().max_w(px(LIST_MAX_WIDTH)).children(list)),
                &self.scroll,
                QUICK_VIEW_SCROLL_DIVIDER,
            ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use chrono::{FixedOffset, NaiveDate, TimeZone, Utc};
    use store::Sidebar;

    use super::{draft_rows, mention_rows, reminder_rows, reminder_time_label};
    use crate::activity::{Actor, Entry, Kind};
    use crate::local_previews::LocalPreview;
    use crate::reminders::{ReminderFilter, ReminderStatus};

    fn entry(id: &str, kind: Kind, minute: u32) -> Entry {
        Entry {
            id: id.to_owned(),
            conversation_id: "19:chat".to_owned(),
            kind,
            message_id: format!("m-{id}"),
            actors: vec![Actor {
                user_id: Some("ada".to_owned()),
                name: "Ada".to_owned(),
            }],
            preview: "@Dana look".to_owned(),
            updated_at: Utc.with_ymd_and_hms(2026, 11, 8, 9, minute, 0).unwrap(),
            ..Entry::default()
        }
    }

    #[test]
    fn mentions_list_only_mentions_newest_first() {
        let entries = [
            entry("a", Kind::Mention, 1),
            entry("b", Kind::Reaction, 2),
            entry("c", Kind::Mention, 3),
        ];
        let offset = FixedOffset::east_opt(0).unwrap().into();
        let today = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let rows = mention_rows(&entries, &Sidebar::default(), today, offset);
        let ids: Vec<_> = rows
            .iter()
            .map(|row| row.message_id.clone().unwrap())
            .collect();
        assert_eq!(ids, ["m-c", "m-a"]);
        assert_eq!(rows[0].author, "Ada");
    }

    #[test]
    fn drafts_skip_unsent_and_unknown_conversations() {
        let previews = HashMap::from([
            ("19:gone".to_owned(), LocalPreview::Draft("lost".to_owned())),
            ("19:chat".to_owned(), LocalPreview::NotSent),
        ]);
        assert!(draft_rows(&previews, &Sidebar::default()).is_empty());
    }

    fn reminder(message_id: &str, hour: u32, completed: bool) -> store::ReminderRecord {
        let remind_at = Utc.with_ymd_and_hms(2026, 12, 21, hour, 0, 0).unwrap();
        store::ReminderRecord {
            conversation_id: "19:chat".to_owned(),
            message_id: message_id.to_owned(),
            root_id: None,
            author_id: None,
            author_name: Some("Ada".to_owned()),
            preview: "Numbers?".to_owned(),
            remind_at,
            created_at: remind_at,
            notified: false,
            completed_at: completed.then_some(remind_at),
        }
    }

    #[test]
    fn reminders_list_due_then_upcoming_then_completed_and_follow_the_chips() {
        let items = [
            reminder("done", 8, true),
            reminder("due", 9, false),
            reminder("later", 15, false),
        ];
        let now = Utc
            .with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
            .unwrap()
            .with_timezone(&chrono::Local);
        let ids = |filter| -> Vec<String> {
            reminder_rows(&items, &Sidebar::default(), filter, now)
                .into_iter()
                .map(|row| row.message_id.unwrap())
                .collect()
        };
        assert_eq!(ids(ReminderFilter::default()), ["due", "later", "done"]);
        let mut filter = ReminderFilter::default();
        filter.toggle(ReminderStatus::Completed);
        assert_eq!(ids(filter), ["done"]);
        filter.toggle(ReminderStatus::Upcoming);
        assert_eq!(ids(filter), ["later", "done"]);
    }

    #[test]
    fn reminder_times_read_like_teams() {
        let now = chrono::Local
            .with_ymd_and_hms(2026, 12, 21, 12, 0, 0)
            .earliest()
            .unwrap();
        let today = chrono::Local
            .with_ymd_and_hms(2026, 12, 21, 10, 30, 0)
            .earliest()
            .unwrap()
            .with_timezone(&Utc);
        let tomorrow = today + chrono::Duration::days(1);
        let clock = crate::format::clock_label(&today.with_timezone(&chrono::Local));
        let date =
            crate::format::day_month_label(tomorrow.with_timezone(&chrono::Local).date_naive());
        assert_eq!(
            reminder_time_label(ReminderStatus::Due, today, now),
            crate::i18n::tr_with("quick_view.reminder_due", &[("time", &clock)])
        );
        assert_eq!(
            reminder_time_label(ReminderStatus::Upcoming, tomorrow, now),
            date
        );
        assert_eq!(
            reminder_time_label(ReminderStatus::Completed, today, now),
            crate::i18n::tr("quick_view.completed")
        );
    }
}
