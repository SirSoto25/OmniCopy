use crate::app::{AppState, Message};
use iced::widget::{button, column, container, row, text};
use iced::{Element, Length};

pub fn view(state: &AppState) -> Element<'_, Message> {
    let mut content = column![text("Target").size(16), text("Recents").size(13)];
    for path in state.recents.iter().take(8) {
        content = content.push(
            row![
                text(path.display().to_string())
                    .size(12)
                    .width(Length::Fill),
                button("Use").on_press(Message::UseTarget(path.clone())),
            ]
            .spacing(8),
        );
    }
    content = content.push(text("Favorites").size(13));
    for path in &state.favorites {
        content = content.push(
            row![
                text(path.display().to_string())
                    .size(12)
                    .width(Length::Fill),
                button("Use").on_press(Message::UseTarget(path.clone())),
                button("Remove").on_press(Message::RemoveFavorite(path.clone())),
            ]
            .spacing(8),
        );
    }
    if state.favorites.is_empty() {
        content = content.push(text("No favorites yet").size(12));
    }
    if let Some(target) = &state.target {
        content = content.push(
            button("Add current target to favorites")
                .on_press(Message::AddFavorite(target.clone())),
        );
    }
    container(content.spacing(8))
        .padding(16)
        .width(Length::Fill)
        .into()
}
