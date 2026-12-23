#[path = "../../ocr.rs"]
mod ocr;
#[path = "../../pixels.rs"]
mod pixels;
use serde_json::{json, Value};

fn main() {
    pixels::run(|image| {
        let result = ocr::read_image(image)?;
        let settings = std::env::var("VOXNIP_PLUGIN_SETTINGS")
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or_default();
        Ok(process(&result, &settings))
    });
}

// Language detection belongs to the local model. The plugin needs no model
// path or raw image access beyond the one flattened selection.
fn process(result: &Value, settings: &Value) -> Value {
    let target = settings["target"].as_str().unwrap_or("zh");
    let mut bounds = [u64::MAX, u64::MAX, 0, 0];
    for word in result["words"].as_array().into_iter().flatten() {
        let [x, y, w, h] = ["x", "y", "w", "h"].map(|key| word[key].as_u64().unwrap_or_default());
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x + w),
            bounds[3].max(y + h),
        ];
    }
    let [x, y, right, bottom] = bounds;
    if x >= right || y >= bottom {
        return json!({"type":"text","text":""});
    }
    json!({"type":"translate","text":result["text"],"language":target,"area":[x,y,right-x,bottom-y]})
}

#[test]
fn requests_only_the_detected_text_in_the_users_target_language() {
    let result = json!({"text":"Blue sky","words":[{"x":10,"y":13,"w":33,"h":12},{"x":43,"y":12,"w":21,"h":15}]});
    assert_eq!(
        process(&result, &json!({"target":"fr"})),
        json!({"type":"translate","text":"Blue sky","language":"fr","area":[10,12,54,15]})
    );
    assert_eq!(
        process(&json!({"text":"","words":[]}), &Value::Null)["type"],
        "text"
    );
}
