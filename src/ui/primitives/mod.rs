//! Reusable, theme-aware building blocks. One component per file; each file
//! also owns its `pub(crate) const CSS` (`ui-<name>` classes) which
//! `ui::stylesheet` concatenates.
//!
//! Catalogue (see docs/features/app-shell.md for props and users):
//! layout: Stack, Grid, Card, Section, SectionHeader, ListRow
//! text/media: Text, Icon, Avatar, CountBadge
//! actions/inputs: Button, Fab, Chip, Tabs, TextField, Switch, Stepper
//! data: Badge, StatTile, ProgressBar, ProgressRing, SegmentedBar
//! overlays: Sheet, ConfirmDialog, Toast
//! states: Spinner, Skeleton, EmptyState, Banner
//! Composed, multi-primitive components live in `crate::ui::patterns`.

pub mod avatar;
pub mod badge;
pub mod banner;
pub mod button;
pub mod card;
pub mod chip;
pub mod confirm_dialog;
pub mod count_badge;
pub mod empty_state;
pub mod fab;
pub mod grid;
pub mod icon;
pub mod list_row;
pub mod progress_bar;
pub mod progress_ring;
pub mod section;
pub mod section_header;
pub mod segmented_bar;
pub mod sheet;
pub mod skeleton;
pub mod spinner;
pub mod stack;
pub mod stat_tile;
pub mod stepper;
pub mod switch;
pub mod tabs;
pub mod text;
pub mod text_field;
pub mod toast;

pub use avatar::{Avatar, AvatarSize};
pub use badge::{Badge, BadgeFill};
pub use banner::Banner;
pub use button::{Button, ButtonSize, ButtonVariant};
pub use card::{Card, CardVariant};
pub use chip::Chip;
pub use confirm_dialog::ConfirmDialog;
pub use count_badge::CountBadge;
pub use empty_state::EmptyState;
pub use fab::Fab;
pub use grid::Grid;
pub use icon::{Icon, IconName};
pub use list_row::ListRow;
pub use progress_bar::{BarMarker, ProgressBar};
pub use progress_ring::ProgressRing;
pub use section::Section;
pub use section_header::SectionHeader;
pub use segmented_bar::{BarSegment, SegmentedBar};
pub use sheet::{Sheet, SheetPlacement};
pub use skeleton::Skeleton;
pub use spinner::Spinner;
pub use stack::{Align, Axis, Stack};
pub use stat_tile::StatTile;
pub use stepper::Stepper;
pub use switch::Switch;
pub use tabs::{TabItem, Tabs, TabsVariant};
pub use text::{Text, TextVariant};
pub use text_field::{FieldKind, TextField};
pub use toast::Toast;
