//! The tree: nodes, permissions, and the edges between them.
//!
//! The game's tree is not a set of independent commands; it is one graph with 2475 nodes, where every
//! literal and every argument is a node and every node may be executable. `execute` and `execute as` and
//! `execute at` share their first literal, `give` and `give <targets>` are different nodes on one path, and
//! which node the input lands on decides both what runs and which permissions are asked for. So the tree
//! here is the same shape, built from the game's own report, and the nodes carry the same four permission
//! levels.

use crate::args::{ArgumentType, Value};

/// A node's index in the tree's arena.
pub type NodeId = usize;

/// The permission level a node requires, as the game names it in the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Permission {
    /// Anyone may use it.
    Always,
    /// Level 2 in the game's terms: the "gamemasters" level.
    Gamemasters,
    /// Level 3.
    Admins,
    /// Level 4, the "owners" level.
    Owners,
}

impl Permission {
    /// The numeric level a command source has to reach.
    #[must_use]
    pub fn level(self) -> u8 {
        match self {
            Self::Always => 0,
            Self::Gamemasters => 2,
            Self::Admins => 3,
            Self::Owners => 4,
        }
    }

    /// The permission a source at `level` holds.
    #[must_use]
    pub fn for_level(level: u8) -> Self {
        match level {
            0 | 1 => Self::Always,
            2 => Self::Gamemasters,
            3 => Self::Admins,
            _ => Self::Owners,
        }
    }
}

/// What a node is.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    /// The root. It has no name and cannot be executed.
    Root,
    /// A literal word, matched exactly.
    Literal(String),
    /// An argument, parsed by its type.
    Argument(ArgumentType),
}

impl NodeKind {
    /// The name a suggestion or an error message shows for this node.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Root => String::new(),
            Self::Literal(text) => text.clone(),
            Self::Argument(argument) => argument.name(),
        }
    }
}

/// Where a node's completions come from when the client asks for suggestions.
#[derive(Debug, Clone, PartialEq)]
pub enum Suggestion {
    /// The argument type's own suggestions.
    None,
    /// The server is asked, because the answer depends on the world.
    AskServer,
    /// A fixed list.
    Literals(Vec<String>),
}

/// One node.
#[derive(Debug, Clone)]
pub struct Node {
    /// Literal, argument or root.
    pub kind: NodeKind,
    /// Whether the game marks this node executable.
    pub executable: bool,
    /// The permission a source needs to use this node.
    pub permission: Permission,
    /// The nodes that may follow this one, in the order the game keeps them.
    pub children: Vec<NodeId>,
    /// Where completions for this node come from.
    pub suggestion: Suggestion,
    /// A redirect target, for trees that hand the rest of the line to another dispatcher.
    pub redirect: Option<NodeId>,
}

impl Node {
    /// A literal node.
    #[must_use]
    pub fn literal(text: impl Into<String>) -> Self {
        Self {
            kind: NodeKind::Literal(text.into()),
            executable: false,
            permission: Permission::Always,
            children: Vec::new(),
            suggestion: Suggestion::None,
            redirect: None,
        }
    }

    /// An argument node.
    #[must_use]
    pub fn argument(argument: ArgumentType) -> Self {
        Self {
            kind: NodeKind::Argument(argument),
            executable: false,
            permission: Permission::Always,
            children: Vec::new(),
            suggestion: Suggestion::None,
            redirect: None,
        }
    }

    /// The root node.
    #[must_use]
    pub fn root() -> Self {
        Self {
            kind: NodeKind::Root,
            executable: false,
            permission: Permission::Always,
            children: Vec::new(),
            suggestion: Suggestion::None,
            redirect: None,
        }
    }
}

/// A whole command tree.
#[derive(Debug, Clone)]
pub struct Tree {
    nodes: Vec<Node>,
    root: NodeId,
}

impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}

impl Tree {
    /// A tree with nothing but a root.
    #[must_use]
    pub fn new() -> Self {
        Self {
            nodes: vec![Node::root()],
            root: 0,
        }
    }

    /// The root node.
    #[must_use]
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// How many nodes the tree holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the tree is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    /// One node.
    #[must_use]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    /// Every node, in the order they were added.
    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// A node that can be changed after it is added, which is how the report loader fills in children and
    /// the permission of nodes whose parent is not known when the node is created.
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id]
    }

    /// Add a node as a child of `parent`, returning its id.
    pub fn add(&mut self, parent: NodeId, node: Node) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(node);
        self.nodes[parent].children.push(id);
        id
    }

    /// Add a literal child.
    pub fn add_literal(&mut self, parent: NodeId, text: impl Into<String>) -> NodeId {
        self.add(parent, Node::literal(text))
    }

    /// Add an argument child.
    pub fn add_argument(&mut self, parent: NodeId, argument: ArgumentType) -> NodeId {
        self.add(parent, Node::argument(argument))
    }

    /// How many nodes are executable, which the game's report states and the tree test pins.
    #[must_use]
    pub fn executable_count(&self) -> usize {
        self.nodes.iter().filter(|node| node.executable).count()
    }

    /// The argument types the tree actually uses, most frequent first, with how many nodes use each.
    ///
    /// This is the number behind the coverage figure: an argument type that appears in the game's tree and
    /// is `Unsupported` here is a command the player cannot type, so it is counted rather than assumed
    /// absent.
    #[must_use]
    pub fn argument_usage(&self) -> Vec<(String, usize)> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for node in &self.nodes {
            if let NodeKind::Argument(argument) = &node.kind {
                let id = argument.id();
                match counts.iter_mut().find(|(name, _)| *name == id) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((id, 1)),
                }
            }
        }
        counts.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
        counts
    }

    /// The values a parse produced, in the order the arguments appear.
    #[must_use]
    pub fn path_text(&self, path: &[NodeId]) -> String {
        path.iter()
            .map(|id| self.nodes[*id].kind.name())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// One argument's parsed value, used by the dispatcher to build the command context.
pub type ArgumentValues = Vec<Value>;
