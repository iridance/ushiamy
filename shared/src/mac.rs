//! macOS 的 UserDefaults 設定。

use objc2_foundation::{NSNumber, NSString, NSUserDefaults};

pub(crate) fn reader() -> impl Fn(&str) -> Option<u32> {
    read
}

fn read(name: &str) -> Option<u32> {
    let value = NSUserDefaults::standardUserDefaults().objectForKey(&NSString::from_str(name))?;
    Some(value.downcast::<NSNumber>().ok()?.as_u32())
}

pub fn write(name: &str, value: u32) {
    let number = NSNumber::new_u32(value);
    unsafe {
        NSUserDefaults::standardUserDefaults().setObject_forKey(Some(&number), &NSString::from_str(name));
    }
}
