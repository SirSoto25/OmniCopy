use crate::app::{AppState, Message};
use crate::theme;
use iced::widget::{button, column, container, row, scrollable, space, text};
use iced::{Alignment, Element, Length};

pub fn view(state: &AppState) -> Element<'_, Message> {
    let palette = theme::palette(state.mode());
    let mut content = column![
        text("Target")
            .size(16)
            .font(theme::semibold())
            .color(palette.text),
        text("RECENTS")
            .size(10)
            .font(theme::semibold())
            .color(palette.muted),
    ]
    .spacing(8);
    if state.recents.is_empty() {
        content = content.push(text("No recent targets yet").size(11).color(palette.muted));
    }
    for path in state.recents.iter().take(8) {
        content = content.push(
            container(
                row![
                    text(path.display().to_string())
                        .size(11)
                        .color(palette.text)
                        .width(Length::Fill),
                    button(text("Use").size(11))
                        .style(theme::button_secondary(palette))
                        .on_press(Message::UseTarget(path.clone())),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::card_alt(palette)),
        );
    }
    content = content.push(
        text("FAVORITES")
            .size(10)
            .font(theme::semibold())
            .color(palette.muted),
    );
    for path in &state.favorites {
        content = content.push(
            container(
                row![
                    text(path.display().to_string())
                        .size(11)
                        .color(palette.text)
                        .width(Length::Fill),
                    button(text("Use").size(11))
                        .style(theme::button_secondary(palette))
                        .on_press(Message::UseTarget(path.clone())),
                    button(text("Remove").size(11))
                        .style(theme::button_ghost(palette))
                        .on_press(Message::RemoveFavorite(path.clone())),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::card_alt(palette)),
        );
    }
    if state.favorites.is_empty() {
        content = content.push(text("No favorites yet").size(11).color(palette.muted));
    }
    if let Some(target) = &state.target {
        content = content.push(
            row![
                space().width(Length::Fill),
                button(text("Add current target to favorites").size(11))
                    .style(theme::button_secondary(palette))
                    .on_press(Message::AddFavorite(target.clone())),
            ]
            .align_y(Alignment::Center),
        );
    }
    container(scrollable(content).style(theme::scrollable(palette)))
        .padding(20)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::card(palette))
        .into()
}
