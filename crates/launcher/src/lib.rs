//! Battle.net `--exec` launching, the Blizzard Agent client and its watchdog. Also owns
//! knowledge of Blizzard's install layout: install discovery and product codes, which the
//! launcher needs to start each game version.
//!
//! Part of [Addonium](https://github.com/addonium-app/addonium).
//!
//! Rules that apply here:
//! - Never handles Battle.net credentials (hard rule 3).
//! - Never writes inside the game install (hard rule 2); discovery only reads.
//! - Undocumented Blizzard behaviour is marked as such and isolated behind traits.

mod build_info;
mod bundle;
mod discovery;
mod flavor_info;
mod icon;
mod locator;
mod products;

pub use build_info::{BuildInfoError, BuildInfoRow, parse_build_info};
pub use bundle::app_short_version;
pub use discovery::{DiscoveryError, discover};
pub use flavor_info::parse_flavor_info;
pub use icon::app_icon_png;
pub use locator::install_root_for;
pub use locator::{InstallLocator, MacOsLocator, NoDefaultLocator, default_locator};
pub use products::{label_from_folder, product_for_folder, product_label};
