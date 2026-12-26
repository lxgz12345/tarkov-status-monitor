//! 给 Windows 可执行文件嵌入与参考程序同款的图标资源。

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=resources/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by Cargo"),
    );
    let icon = manifest_dir.join("resources").join("icon.ico");

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(icon.to_str().expect("icon path must be valid UTF-8"));
    resource.set("ProductName", "逃离塔科夫服务状态监控");
    resource.set("FileDescription", "逃离塔科夫服务状态监控");
    // 图标是必须交付的一部分；缺少 rc.exe 等资源编译问题应该让构建明确失败。
    resource
        .compile()
        .expect("embed Windows icon resource (requires Windows SDK rc.exe)");
}
