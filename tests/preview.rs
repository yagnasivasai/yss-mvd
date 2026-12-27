use super::*;
#[test]
fn filters_streams() {
    let data = serde_json::json!({"formats":[{"height":240,"vcodec":"avc","acodec":"aac"},{"height":144,"vcodec":"vp9","acodec":"none"},{"height":144,"vcodec":"vp9","acodec":"none"},{"height":720,"vcodec":"none"}]});
    assert_eq!(heights(&data, false), ["240p", "144p"]);
    assert_eq!(heights(&data, true), ["144p"]);
}

#[test]
fn estimates_muxed_and_separate_files() {
    let s = Sizes::read(&serde_json::json!({"duration":100,"formats":[
        {"height":360,"vcodec":"avc","acodec":"aac","filesize":1000000},
        {"height":720,"vcodec":"vp9","acodec":"none","filesize_approx":4000000},
        {"vcodec":"none","acodec":"opus","abr":128}
    ]}));
    assert_eq!(s.estimate(0, "360p"), Some(1000000.));
    assert_eq!(s.estimate(3, "360p"), None);
    assert_eq!(s.estimate(0, "720p"), Some(5600000.));
    assert_eq!(s.estimate(3, "720p"), Some(5600000.));
    assert_eq!(s.estimate(2, "192K"), Some(2400000.));
    assert_eq!(Sizes::default().estimate(2, "320K"), None);
}
