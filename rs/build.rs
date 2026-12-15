// 把预编译的资源（图标 + 版本信息）链接进 exe。
// app.res 由 res/build-res.ps1 用 Windows SDK 的 rc.exe 生成；
// 之所以预编译而不是用 winres/embed-resource，是为了不给构建引入额外依赖。
fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let res = dir.join("res").join("app.res");
    if res.is_file() {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=res/app.res 不存在，exe 将没有图标和版本信息（先跑 res/build-res.ps1）");
    }
    println!("cargo:rerun-if-changed=res/app.res");
    println!("cargo:rerun-if-changed=res/app.rc");
}