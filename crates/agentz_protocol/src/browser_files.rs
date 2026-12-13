//! What the web app keeps on a machine in place of the files the desktop app keeps in its data
//! directory (design/network-access, decision 7 A): a browser has no folders, and its storage
//! holds a few megabytes, so the picture behind its window and Shared's skills are kept by the
//! server of its first machine, as the desktop app's are beside This Mac's server.

use serde::{Deserialize, Serialize};

use crate::skills::SkillFile;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BrowserFilesRequest {
    /// Copies a picture for behind the window, as the app's Choose… does: turned as its camera
    /// says, scaled down, and once more small and blurred. `data` is the picture's bytes in
    /// base64. Answered with [`BrowserFilesResponse::Picture`], the copies' name, which the
    /// server's pages show it by too.
    ImportBackground {
        data: String,
    },
    /// One copy, sharp or softened: [`BrowserFilesResponse::Data`], a JPEG in base64.
    BackgroundPicture {
        name: String,
        soften: bool,
    },
    /// Deletes both copies of a picture a browser imported, once it no longer shows it.
    ForgetBackground {
        name: String,
    },
    /// Keeps a skill's files as one of Shared's, named as their `SKILL.md` says:
    /// [`BrowserFilesResponse::SkillAdded`] with its name.
    AddSharedSkill(Vec<SkillFile>),
    /// One of Shared's skills' files: [`BrowserFilesResponse::SkillFiles`].
    SharedSkill(String),
    DeleteSharedSkill(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BrowserFilesResponse {
    Picture(String),
    Data(String),
    SkillAdded(String),
    SkillFiles(Vec<SkillFile>),
}
