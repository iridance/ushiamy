include!("../build_resource.rs");

fn main() {
    // 順序對應 setup 登錄時用的圖示索引：0 深色模式、1 淺色模式
    embed_resources(&["shrimp-dark.ico", "shrimp-light.ico"], "", "ushiamy.dll", "有蝦米輸入法");
}
