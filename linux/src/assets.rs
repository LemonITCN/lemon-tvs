//! 编进程序的图片（build.rs 生成；缺文件时为 None）。

use gtk::prelude::*;
use gtk::{gdk, glib};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

/// 图片 → 控件；没有图片时用系统符号图标
pub fn image(bytes: Option<&'static [u8]>, size: i32, fallback_icon: &str) -> gtk::Image {
    let img = bytes
        .and_then(|b| gdk::Texture::from_bytes(&glib::Bytes::from_static(b)).ok())
        .map(|t| gtk::Image::from_paintable(Some(&t)))
        .unwrap_or_else(|| gtk::Image::from_icon_name(fallback_icon));
    img.set_pixel_size(size);
    img.set_size_request(size, size);
    img
}
