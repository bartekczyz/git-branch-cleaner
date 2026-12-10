//! Git Branch Cleaner: deletes local branches whose upstream is missing or gone.
//! Host glue lives here and in `git`; `refs`, `model`, `report` and `ui` are pure.

pub mod messages;
pub mod model;
pub mod refs;
pub mod report;
pub mod ui;

use crate::messages::EMPTY_HINT;
use openidea_plugin::views::{View, Viewport, Views};
use openidea_plugin::{Error, Invocation, Plugin, register_plugin};

pub const VIEW: &str = "branches";
pub const COMMAND_DELETE_OLD_BRANCHES: &str = "delete-old-branches";
pub const COMMAND_RESTORE_BRANCHES: &str = "restore-branches";

#[derive(Default)]
pub struct BranchCleaner {}

impl Plugin for BranchCleaner {
    fn run_command(&mut self, id: &str, _ctx: &Invocation, _arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            COMMAND_DELETE_OLD_BRANCHES | COMMAND_RESTORE_BRANCHES => Err("not implemented yet".into()),
            _ => Err(format!("unknown command {id}").into()),
        }
    }
}

impl Views for BranchCleaner {
    fn render(&mut self, view: &str, _viewport: Option<Viewport>, _ctx: &Invocation) -> Result<View, Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        Ok(View::message(EMPTY_HINT))
    }
}

register_plugin!(BranchCleaner, views);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;
    use openidea_plugin::views::Body;

    #[test]
    fn the_view_starts_with_a_hint() {
        let host = MockHost::install();
        let view = BranchCleaner::default().render(VIEW, None, &host.invocation()).unwrap();
        assert_eq!(view.body, Body::Message(EMPTY_HINT.into()));
    }

    #[test]
    fn unknown_views_and_commands_fail() {
        let host = MockHost::install();
        let mut plugin = BranchCleaner::default();
        assert_eq!(plugin.render("other", None, &host.invocation()).unwrap_err(), Error::NotFound("other".into()));
        assert!(plugin.run_command("nope", &host.invocation(), None).is_err());
    }
}
