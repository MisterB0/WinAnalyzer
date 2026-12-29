//! What a view produces: everything needed to draw it, independent of the tree.

use crate::file_type::FileType;
use crate::tree::NodeId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Boxes,
    Cloud,
    Tree,
}

#[derive(Clone, Copy, Debug)]
pub struct ViewOptions {
    /// Maximum number of points, at least 1.
    pub budget: usize,
    /// Bytes known to be in use but not found yet. Ignored when `finished`.
    pub unread: u64,
    /// While `false`, folders keep their order so that everything grows in place.
    pub finished: bool,
    /// The picture is looked at from one side only. Changes the layout of the tree.
    pub flat: bool,
    /// Seconds since 1970, to tell the age of files.
    pub now: u32,
}

/// Identifies a point across scenes, so that it can move from its old to its new place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointKey {
    File(NodeId),
    /// Stands for everything in and below a folder that has no point of its own.
    Rest(NodeId),
}

#[derive(Clone, Debug)]
pub struct ScenePoint {
    pub key: PointKey,
    /// The folder the point belongs to. It is among the boxes of the scene.
    pub dir: NodeId,
    pub file_type: FileType,
    pub bytes: u64,
    /// Number of files the point stands for.
    pub count: u64,
    pub pos: [f64; 3],
    pub radius: f64,
    /// Outside of the opened folder.
    pub dimmed: bool,
}

/// A folder and the space it takes up. Only the box view draws its outline.
#[derive(Clone, Debug)]
pub struct SceneBox {
    pub dir: NodeId,
    pub parent: Option<NodeId>,
    /// 0 for the opened folder, positive inside of it, negative around it.
    pub level: i32,
    pub center: [f64; 3],
    pub half: [f64; 3],
    pub bytes: u64,
    /// In the box view, set for the largest direct subfolders of the opened folder.
    pub label: Option<String>,
}

/// What a [`SceneLabel`] names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LabelText {
    Folder(NodeId, String),
    Type(FileType),
    New,
    Old,
}

/// Text at a fixed place, for views without outlines.
#[derive(Clone, Debug)]
pub struct SceneLabel {
    pub text: LabelText,
    /// 0 if there is no size to show.
    pub bytes: u64,
    pub pos: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub view: View,
    pub flat: bool,
    pub focus: NodeId,
    /// Middle and typical extent of the opened folder.
    pub center: [f64; 3],
    pub size: f64,
    pub points: Vec<ScenePoint>,
    pub boxes: Vec<SceneBox>,
    pub labels: Vec<SceneLabel>,
    /// Center and half size of the space that has not been scanned yet.
    pub unread: Option<([f64; 3], [f64; 3])>,
}
