//! MosaicCraft – a Windows desktop app for designing artistic mosaics.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("MosaicCraft is a Windows-only application.");

mod app;
mod artfill;
mod canvas;
mod export;
mod geom;
mod model;
mod guide;
mod palette_io;
mod pdf;
mod panels;
mod refimage;
mod render3d;
mod texture;
mod tilelist;
#[cfg(test)]
mod scenarios;
mod theme;

use eframe::egui;
use std::sync::Arc;

/// A small mosaic of warm tesserae as the window icon.
fn icon() -> egui::IconData {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let colors = [[0xcb, 0xa7, 0x6a], [0x8a, 0x2b, 0x1d], [0x3e, 0x6b, 0x55], [0xd9, 0xa3, 0x3a], [0x24, 0x4a, 0x6b], [0xec, 0xe4, 0xda]];
    let cell = 16u32;
    let gap = 2u32;
    for y in 0..size {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            let (cx, cy) = (x / cell, y / cell);
            let (lx, ly) = (x % cell, y % cell);
            let inside = lx >= gap / 2 && lx < cell - gap / 2 && ly >= gap / 2 && ly < cell - gap / 2;
            let c = if inside { colors[((cx * 7 + cy * 3 + cx * cy) % colors.len() as u32) as usize] } else { [0x20, 0x24, 0x2a] };
            rgba[i] = c[0];
            rgba[i + 1] = c[1];
            rgba[i + 2] = c[2];
            rgba[i + 3] = 255;
        }
    }
    egui::IconData { rgba, width: size, height: size }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(app::APP_NAME)
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0])
            .with_icon(Arc::new(icon())),
        persist_window: true,
        ..Default::default()
    };
    eframe::run_native(app::APP_NAME, options, Box::new(|cc| Ok(Box::new(app::MosaicApp::new(cc)))))
}
