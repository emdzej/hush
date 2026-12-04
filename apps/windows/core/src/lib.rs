//! Everything in the Windows app that does not need Windows: where a popup goes, what a row says, how keys
//! map to actions, and the popup's state. Behaviour mirrors `apps/macos` (HushKit and Popup.swift); the
//! tests here pin it down so the Win32 layer can stay thin.

pub mod badge;
pub mod i18n;
pub mod display;
pub mod flows;
pub mod formats;
pub mod geometry;
pub mod keys;
pub mod manage;
pub mod model;
pub mod phrase;
