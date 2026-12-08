//! Settings › Usage's Cloud section (topic 13 C): each signed-in provider account's balance,
//! price and what its machines ran. Apart because it's drawn on the Usage page, not Machines.

use agentz_protocol::cloud::{CloudUsage, Provider};
use gpui::{AnyElement, FontWeight, SharedString};
use ui::prelude::*;

use super::super::render_section;
use crate::cloud_machines::{
    about_label, dollars, duration_label, hours_of_balance, provider_icon, signed_in_account,
};
use crate::machines::Machines;

/// Settings › Usage's column naming what's counted.
const USAGE_LABEL_WIDTH: Pixels = px(90.);

/// Settings › Usage's Cloud section (topic 13 C): an entry per signed-in provider account, with
/// Proton's balance, how long it runs a computer and what its computers ran. These are this Mac's accounts, whichever machine's
/// agents the page shows.
pub(in super::super) fn render_cloud_usage(cx: &App) -> Option<AnyElement> {
    let cloud = Machines::local(cx).read(cx).cloud().clone();
    let accounts: Vec<AnyElement> = Provider::ALL
        .into_iter()
        .filter_map(|provider| {
            let state = cloud.provider(provider)?;
            let account = signed_in_account(Some(state))?;
            Some(render_cloud_usage_account(
                provider,
                &account,
                state.usage.as_ref(),
            ))
        })
        .collect();
    (!accounts.is_empty()).then(|| render_section("Cloud", accounts, cx))
}

/// An account's entry: the provider's mark, name, account and price, Add Credit where it bills
/// a balance, then a line per thing counted.
fn render_cloud_usage_account(
    provider: Provider,
    account: &str,
    usage: Option<&CloudUsage>,
) -> AnyElement {
    let description = provider.description();
    let slug = description.program;
    let line = |label: &'static str| {
        h_flex().gap_3().child(
            div()
                .w(USAGE_LABEL_WIDTH)
                .flex_none()
                .child(Label::new(label).size(LabelSize::Small).color(Color::Muted)),
        )
    };
    let value = |text: String, color: Color| {
        div().flex_1().min_w_0().child(
            Label::new(text)
                .size(LabelSize::Small)
                .color(color)
                .truncate(),
        )
    };
    let lines: Vec<AnyElement> = match usage {
        Some(CloudUsage::Balance {
            balance_micro_usd,
            running_hours,
            charged_micro_usd,
        }) => {
            let (balance, color) = match balance_micro_usd {
                Some(balance) => {
                    let lasts = description
                        .hourly_micro_usd
                        .map(|hourly| hours_of_balance(*balance, hourly));
                    let text = match lasts {
                        Some(hours) if *balance > 0 => format!(
                            "{} · {} of one {}",
                            dollars(*balance),
                            about_label(hours),
                            description.noun
                        ),
                        _ => dollars(*balance),
                    };
                    let color = if *balance <= 0 {
                        Color::Error
                    } else if lasts.is_some_and(|hours| hours < 24.) {
                        Color::Warning
                    } else {
                        Color::Default
                    };
                    (text, color)
                }
                None => ("No prepaid balance".to_string(), Color::Muted),
            };
            // Proton doesn't say over what period its runtime is counted.
            let ran = format!(
                "{} · {} charged",
                duration_label((running_hours.max(0.) * 3600.).round() as u64),
                dollars(*charged_micro_usd)
            );
            vec![
                line("Balance")
                    .child(value(balance, color))
                    .into_any_element(),
                line("Run time")
                    .child(value(ran, Color::Default))
                    .into_any_element(),
            ]
        }
        Some(CloudUsage::NotBilled) => vec![
            Label::new("Billing isn't on for this account.")
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element(),
        ],
        None => Vec::new(),
    };
    let add_credit = description.add_credit.map(|url| {
        div()
            .flex_none()
            .debug_selector(move || format!("usage-cloud-{slug}-add-credit"))
            .child(
                Button::new(
                    SharedString::from(format!("usage-cloud-{slug}-add-credit")),
                    "Add Credit",
                )
                .style(ButtonStyle::Subtle)
                .label_size(LabelSize::Small)
                .color(Color::Muted)
                .end_icon(
                    Icon::new(IconName::ArrowUpRight)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .on_click(move |_, _, cx| cx.open_url(url)),
            )
    });
    v_flex()
        .debug_selector(move || format!("usage-cloud-{slug}"))
        .px_4()
        .py_3()
        .gap_2p5()
        .child(
            h_flex()
                .min_h(px(20.))
                .gap_2()
                .child(
                    Icon::new(provider_icon(provider))
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(Label::new(description.name).weight(FontWeight::MEDIUM))
                .child(
                    div().flex_1().min_w_0().child(
                        Label::new(format!("{account} · {}", description.price))
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
                .children(add_credit),
        )
        .children(lines)
        .into_any_element()
}
