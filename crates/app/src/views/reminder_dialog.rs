//! Teams' "Create a custom reminder" dialog: the Custom choice of Remind me and Edit reminder.

use chrono::{DateTime, Local, NaiveDate, NaiveTime, Utc};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::date_picker::{DatePicker, DatePickerEvent, DatePickerState};
use gpui_kit::component::dialog::{Dialog, DialogFooter};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::time_field::{HourCycle, TimeField, TimeFieldEvent, TimeFieldState};
use gpui_kit::component::{Disableable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;

use super::message_actions::RemindAction;
use super::new_meeting_dialog::labeled;
use crate::i18n::tr;
use crate::reminders::{custom_at, custom_default, custom_times};
use crate::theme;

pub const CUSTOM_REMINDER_TAG: &str = "custom-reminder";
const DIALOG_WIDTH: f32 = 400.;
const FIELD_GAP: f32 = 12.;
const TEXT_SIZE: f32 = 13.;
const DATE_FORMAT: &str = "%a %b %-d %Y";
const DATE_FIELD_WIDTH: f32 = 200.;
const TIME_FIELD_WIDTH: f32 = 104.;
const TIME_LIST_HEIGHT: f32 = 240.;

struct CustomReminderForm {
    date: Entity<DatePickerState>,
    time: Entity<TimeFieldState>,
    _subscriptions: Vec<Subscription>,
}

impl CustomReminderForm {
    fn new(start: DateTime<Local>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let today = Local::now().date_naive();
        let date = cx.new(|cx| {
            let mut picker = DatePickerState::new(window, cx)
                .date_format(DATE_FORMAT)
                .first_day_of_week(app_base::format::regional_first_day())
                .disabled_matcher(move |day: &NaiveDate| *day < today);
            picker.set_date(start.date_naive(), window, cx);
            picker
        });
        let hour_cycle = if app_base::format::twelve_hour_clock() {
            HourCycle::H12
        } else {
            HourCycle::H23
        };
        let time = cx.new(|cx| {
            let mut field = TimeFieldState::new(window, cx).hour_cycle(hour_cycle);
            field.set_time(start.time(), window, cx);
            field
        });
        let subscriptions = vec![
            cx.subscribe(&date, |_, _, _: &DatePickerEvent, cx| cx.notify()),
            cx.subscribe(&time, |_, _, _: &TimeFieldEvent, cx| cx.notify()),
        ];
        CustomReminderForm {
            date,
            time,
            _subscriptions: subscriptions,
        }
    }

    /// The picked moment, or `None` while it lies in the past: Teams keeps Add off then.
    fn chosen(&self, cx: &App) -> Option<DateTime<Local>> {
        let date = self.date.read(cx).date().start()?;
        let at = custom_at(date, self.time.read(cx).time())?;
        (at > Local::now()).then_some(at)
    }

    fn pick_time(&mut self, time: NaiveTime, window: &mut Window, cx: &mut Context<Self>) {
        self.time
            .update(cx, |field, cx| field.set_time(time, window, cx));
        cx.notify();
    }
}

impl Render for CustomReminderForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = cx.entity();
        let current = self.time.read(cx).time();
        let times = Button::new("custom-reminder-times")
            .ghost()
            .icon(IconName::ChevronDown)
            .tooltip(tr("state.reminder.custom_time"))
            .dropdown_menu(move |menu, _, _| {
                custom_times()
                    .into_iter()
                    .fold(menu, |menu, time| {
                        let form = form.clone();
                        menu.item(
                            PopupMenuItem::new(app_base::format::clock_label(&time))
                                .checked(time == current)
                                .on_click(move |_, window, cx| {
                                    form.update(cx, |form, cx| form.pick_time(time, window, cx))
                                }),
                        )
                    })
                    .max_h(px(TIME_LIST_HEIGHT))
                    .scrollable(true)
            });
        v_flex()
            .debug_selector(|| CUSTOM_REMINDER_TAG.into())
            .gap(px(FIELD_GAP))
            .child(
                div()
                    .text_size(px(TEXT_SIZE))
                    .text_color(theme::text_muted())
                    .child(tr("state.reminder.custom_subtitle")),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_end()
                    .child(div().w(px(DATE_FIELD_WIDTH)).child(labeled(
                        &tr("state.reminder.custom_date"),
                        DatePicker::new(&self.date).cleanable(false),
                    )))
                    .child(labeled(
                        &tr("state.reminder.custom_time"),
                        h_flex()
                            .gap(px(2.))
                            .items_center()
                            .child(
                                div()
                                    .w(px(TIME_FIELD_WIDTH))
                                    .child(TimeField::new(&self.time)),
                            )
                            .child(times),
                    )),
            )
    }
}

/// Opens the dialog on the reminder's own time when `current` is set, as Teams does when it
/// edits one, otherwise on the next half hour. Add sets the reminder through `remind`.
pub fn open_custom_reminder(
    remind: RemindAction,
    current: Option<DateTime<Utc>>,
    window: &mut Window,
    cx: &mut App,
) {
    let start = custom_default(current, Local::now());
    let form = cx.new(|cx| CustomReminderForm::new(start, window, cx));
    window.open_dialog(cx, move |dialog: Dialog, _, cx| {
        let (submit_form, remind) = (form.clone(), remind.clone());
        let ready = form.read(cx).chosen(cx).is_some();
        let footer = DialogFooter::new()
            .child(
                Button::new("custom-reminder-cancel")
                    .label(tr("common.cancel"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("custom-reminder-add")
                    .primary()
                    .label(tr("state.reminder.custom_add"))
                    .disabled(!ready)
                    .on_click(move |_, window, cx| {
                        let Some(at) = submit_form.read(cx).chosen(cx) else {
                            return;
                        };
                        window.close_dialog(cx);
                        remind(at.with_timezone(&Utc), window, cx);
                    }),
            );
        dialog
            .title(tr("state.reminder.custom_title"))
            .w(px(DIALOG_WIDTH))
            .child(form.clone())
            .footer(footer)
    });
}
