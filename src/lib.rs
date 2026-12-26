//! 逃离塔科夫服务状态监控的核心模块，供控制台程序和 GPUI 桌面界面共用。

pub mod gui;
pub mod monitor;
pub mod notify;
pub mod pause;
pub mod settings;
pub mod sound;
pub mod status;
pub mod system_notify;

#[cfg(test)]
mod test_util;
