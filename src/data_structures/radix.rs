#![allow(dead_code)]
use crate::data_structures::lru_cache::Cache;
use std::net::TcpStream;

/// This refers to variable path parameters in a request and is different
/// from query parmas.
/// at registration: /foo/bar/:bazId
///
/// GET foo/bar/420?sort=date
/// the only path params here is the pair (bazId, 420)  
/// TODO: pathParams are usually tiny and does not need to be a vec,
#[derive(Debug)]
pub struct Params<'edge, 'uri> {
    // 'edge is the label of the node (named or c_all)
    pairs: Vec<(&'edge str, &'uri str)>,
}

// why would Request need params here ??, it would not be available until later
pub struct Request<'edge, 'uri> {
    method: &'uri str,
    path: &'uri str,
    params: Params<'edge, 'uri>,
    query: &'uri str, // we want to separate the query from the path (so we do not confuse lookup)
}

type HandlerFn = fn(&mut Cache, &mut TcpStream, &Params) -> std::io::Result<()>;

pub mod node {
    use crate::data_structures::radix::{HandlerFn, Params};

    #[derive(Debug)]
    pub struct LookupError;

    #[derive(Debug)]
    pub struct InsertionError;

    #[derive(Debug, PartialEq, Eq, Default)]
    pub enum Kind {
        Root,
        Named,
        #[default]
        CatchAll,
        Static,
    }

    #[derive(Default, Debug)]
    struct Node {
        // edge gives us the necessary char sequence to get to a node
        // when searching the children, we have to check if the edge matches
        // the current uri path.
        // Root Node is always empty::
        edge: String,
        priority: u32,
        kind: Kind,
        children: Vec<Node>,
        // Nodes are allowed one catch all or named child
        // TODO: allow a named node to replace catch all but reject otherwise
        named_or_catch_all: Option<Box<Node>>,
        handler: Option<HandlerFn>,
    }

    impl Node {
        pub fn new() -> Self {
            Self {
                edge: String::new(),
                priority: 0,
                kind: Kind::Root,
                children: Vec::new(),
                named_or_catch_all: None,
                handler: None,
            }
        }

        // ! Not useful
        pub fn is_leaf(&self) -> bool {
            self.children.is_empty() && self.named_or_catch_all.is_none()
        }

        fn is_named(segment: &str) -> bool {
            segment.starts_with("/:") || segment.chars().next() == Some(':')
        }

        // * we optimized the Node ds; Because at each level only one catch-all or
        // * named Node is allowed, we can separately store this child, allowing lookup to be
        // * feasible, by storing a ptr to this Node on lookup where are there are multiple valid
        // * paths.
        // attaches parent and child Node if child some, else it returns the parent node unchanged
        fn attach(mut parent: Node, child: Option<Node>) -> Node {
            if let Some(c) = child {
                match c.kind {
                    Kind::Named | Kind::CatchAll => parent.named_or_catch_all = Some(Box::new(c)),
                    _ => parent.children.push(c),
                }
            }
            parent
        }

        fn create_node_kind(seg: &str) -> Kind {
            match seg.as_bytes().first() {
                Some(b':') => Kind::Named,
                Some(b'*') => Kind::CatchAll,
                _ => Kind::Static,
            }
        }

        fn look_up<'edge, 'uri>(
            root: &'edge Node,
            mut route: &'uri str,
        ) -> Result<(HandlerFn, Params<'edge, 'uri>), LookupError> {
            let mut cur_node = root;
            let mut path_params: Vec<(&'edge str, &'uri str)> = vec![];
            // wa want a stack of pointer to catch all or named nodes that we could
            // have taken but couldn't because static nodes have a higher priority.
            // and we store the state of route at the point we found the split
            let mut checkpoint: Vec<(&Node, &'uri str)> = vec![];

            while !checkpoint.is_empty() || !route.is_empty() {
                if route.is_empty() && cur_node.handler.is_some() {
                    break;
                }

                let first = route.chars().next();
                match cur_node
                    .children
                    .iter()
                    .position(|c| c.edge.chars().next() == first)
                {
                    // if not in the static children, check the catch_all or named node
                    // and push onto the params vector
                    None => {
                        if let Some(ref named_or_all) = cur_node.named_or_catch_all {
                            Self::lookup_helper(
                                named_or_all.as_ref(),
                                &mut route,
                                &mut path_params,
                            )?;
                            cur_node = named_or_all.as_ref();
                        } else {
                            if !checkpoint.is_empty() {
                                // return to the last checkpoints, where we diverged
                                let state: (&Node, &'uri str) = checkpoint.pop().unwrap();
                                cur_node = state.0;
                                route = state.1;
                            } else {
                                return Err(LookupError);
                            }
                        }
                    }
                    // None => match cur_node.named_or_catch_all {
                    //     Some(ref catch_or_named) => {
                    //         match (*catch_or_named).kind {
                    //             Kind::Named => {
                    //                 // if it is a named node, strip to next `/` or consume all
                    //                 let limit = route.find('/').unwrap_or(route.len());
                    //                 let value = &route[..limit];
                    //                 route = &route[limit..];
                    //                 // TODO: Params.push (name and value)
                    //                 path_params.push((&catch_or_named.edge, value));
                    //             }
                    //             Kind::CatchAll => {
                    //                 // ? take everything, this is safe because we reject any segments
                    //                 // ? after the `*` in the insertion
                    //                 let value = route; // take all and leave with lenght 0
                    //                 path_params.push((&catch_or_named.edge, value));
                    //                 route = "";
                    //             }
                    //             // Invalid state, we should not be able to get here
                    //             _ => return Err(LookupError),
                    //         }
                    //         cur_node = catch_or_named.as_ref();
                    //     }
                    //     None => {
                    //         if !checkpoint.is_empty() {
                    //             // return to the last checkpoints, where we diverged
                    //             let state: (&Node, &'uri str) = checkpoint.pop().unwrap();
                    //             cur_node = state.0;
                    //             route = state.1;
                    //         } else {
                    //             return Err(LookupError);
                    //         }
                    //     }
                    // },
                    Some(i) => {
                        let child = &cur_node.children[i];
                        // check if catch all or named is present
                        // if let Some(ref boxed_node) = cur_node.named_or_catch_all {
                        //     checkpoint.push((boxed_node.as_ref(), route))
                        // }

                        // route.suffix(commonElements) returning the last (route.length - elementsFound)
                        let common = Self::common_prefix_len(&child.edge, route);

                        // ! for static nodes, we should check that common_len == edge.len() but even this is not enough
                        // ! to know if we are on the right path e.g `/users/new` and `/users/:uname (ned)`, we take the
                        // ! new because static has priority but using the length heuristic is not enoug, check (exact match)
                        // ! if not look in the special nodes or go back to check point.
                        if common == child.edge.len() {
                            // exact match, this way we are
                            cur_node = child;
                            route = &route[common..];
                            // we still add the special node in case we need to backtrack
                            if let Some(ref boxed_node) = cur_node.named_or_catch_all {
                                checkpoint.push((boxed_node.as_ref(), route));
                            }
                        } else if let Some(ref boxed_node) = cur_node.named_or_catch_all {
                            // we do not need to update route ourselves, this helper extracts until the next `/` or the rest of the uri
                            Self::lookup_helper(boxed_node.as_ref(), &mut route, &mut path_params)?;
                            cur_node = boxed_node;
                        } else {
                            // go back to a saved checkpoint
                            if !checkpoint.is_empty() {
                                // return to the last checkpoints, where we diverged
                                let state: (&Node, &'uri str) = checkpoint.pop().unwrap();
                                cur_node = state.0;
                                route = state.1;
                            } else {
                                return Err(LookupError);
                            }
                        }
                    }
                }
            }

            // route must be empty, so we just need match current's node handler here
            match cur_node.handler {
                Some(f) => Ok((f, Params { pairs: path_params })),
                None => Err(LookupError),
            }
        }

        // ? do we need the result type, every route either returns the registered handler
        // ? or returns the 404 Error Handler.
        // splits the route and captures params
        fn lookup_helper<'edge, 'uri>(
            node: &'edge Node,
            route: &mut &'uri str,
            params: &mut Vec<(&'edge str, &'uri str)>,
        ) -> Result<(), LookupError> {
            let current = *route;

            match node.kind {
                Kind::Named => {
                    let limit = current.find('/').unwrap_or(current.len());
                    let (value, remaining) = current.split_at(limit);

                    params.push((node.edge.as_str(), value));
                    *route = remaining;
                }
                Kind::CatchAll => {
                    params.push((node.edge.as_str(), current));
                    *route = "";
                }
                _ => return Err(LookupError),
            }

            Ok(())
        }

        pub fn insert(
            &mut self,
            route: &'static str,
            handler: HandlerFn,
        ) -> Result<(), InsertionError> {
            if route.is_empty() {
                return Err(InsertionError);
            }
            self.insert_below(route, handler)
        }

        /// `route` is the part of the path that remains *after* this node's edge.
        fn insert_below(&mut self, route: &str, handler: HandlerFn) -> Result<(), InsertionError> {
            // The route ends exactly at this node.
            if route.is_empty() {
                if self.handler.is_some() {
                    return Err(InsertionError); // duplicate
                }
                // ? CASE: Route  is a prefix of the node (already splitted, with handlers taken out)
                // ? Updates prefix with its handler
                self.handler = Some(handler);
                self.priority += 1;
                return Ok(());
            }

            let first = route.chars().next();
            match self
                .children
                .iter()
                .position(|c| c.edge.chars().next() == first)
            {
                // ? CASE V: No child shares a first char: new leaf.
                None => {
                    // ? if no children are found, check if there is a special node
                    // ? to use this node we must exactly match the label of this node; because we allow 1 special node per level
                    // ? if exact match, insert below the special node, else create the leaf node for the new insertion
                    // ? we reject this leaf node if it is a special node (we already have one present).
                    // ? if there wasn't a special node from the beginning, we accept it.
                    if let Some(ref mut named_or_all) = self.named_or_catch_all {
                        // the path to take is now through the special nodes
                        let label = &named_or_all.edge;
                        // to go through this special node, the segment must be an exact match.
                        if route.starts_with(label) {
                            named_or_all.insert_below(&route[label.len()..], handler)?;
                        } else {
                            // add to children
                            let leaf = Node::leaf(route, handler)?;
                            match leaf.kind {
                                Kind::Static => self.children.push(leaf),
                                // we reject a special nodes here
                                _ => return Err(InsertionError),
                            }
                        }
                    } else { // no special node, we always accept the leaf 
                        let leaf = Node::leaf(route, handler)?;
                        match leaf.kind {
                            Kind::Root | Kind::Static => self.children.push(leaf),
                            Kind::Named | Kind::CatchAll => {
                                self.named_or_catch_all = Some(Box::new(leaf))
                            }
                        }
                    }
                }
                Some(i) => {
                    let child = &mut self.children[i];
                    let common = Self::common_prefix_len(&child.edge, route);

                    // Route diverges inside the child's edge: split it first.
                    // III: child has an handler: team, insert(test) -> split it into [te[am]] and handler
                    // Diverge in the middle.
                    if common < child.edge.len() {
                        child.split(common);
                    }
                    // common == edge.len() or prefixes have been split and extracted
                    child.insert_below(&route[common..], handler)?;
                }
            }

            // Only reached on success, so a rejected duplicate never touches priorities.
            self.priority += 1;
            Ok(())
        }

        /// te[am] split at 2 -> te[ [am] ]. The routes through this node are unchanged,
        /// so its priority stays the same.
        fn split(&mut self, at: usize) {
            let lower = Node {
                edge: self.edge.split_off(at),
                priority: self.priority,
                kind: std::mem::replace(&mut self.kind, Kind::Static),
                children: std::mem::take(&mut self.children),
                named_or_catch_all: self.named_or_catch_all.take(),
                handler: self.handler.take(),
            };

            self.children.push(lower);
        }

        // splits a route into segments, this way we can correctly identify the node type
        // e.g foo/bar/:baz => insertion would be foo (static), `/` (static), ... `:baz` (named)
        fn tokenize(route: &str) -> Vec<&str> {
            let mut out = Vec::new();
            let mut rest = route;
            while !rest.is_empty() {
                let end = if rest.starts_with('/') {
                    1
                } else {
                    rest.find('/').unwrap_or(rest.len())
                };
                out.push(&rest[..end]);
                rest = &rest[end..];
            }
            out
        }

        fn leaf(route: &str, handler: HandlerFn) -> Result<Node, InsertionError> {
            let toks = Self::tokenize(route);
            // a catch-all must be the last token
            if let Some(pos) = toks.iter().position(|t| t.starts_with('*')) {
                if pos != toks.len() - 1 {
                    return Err(InsertionError);
                }
            }
            // a `*` anywhere other than the start of a segment is not a catch-all
            if toks.iter().any(|t| !t.starts_with('*') && t.contains('*')) {
                return Err(InsertionError);
            }

            let mut handler = Some(handler);
            let mut child: Option<Node> = None;
            for tok in toks.into_iter().rev() {
                let node = Node {
                    edge: tok.to_owned(),
                    priority: 1,
                    kind: Self::create_node_kind(tok),
                    handler: handler.take(), // only the deepest node gets it
                    ..Default::default()
                };
                child = Some(Self::attach(node, child));
            }
            child.ok_or(InsertionError)
        }

        pub fn common_prefix_len(s1: &str, s2: &str) -> usize {
            s1.chars()
                .zip(s2.chars())
                .take_while(|(left, right)| left == right)
                .count()
        }

        // Pretty-print the trie, one node per line
        pub fn debug_tree(&self) -> String {
            let mut out = String::new();
            self.write_tree(&mut out, "", true, true);
            out
        }

        fn write_tree(&self, out: &mut String, prefix: &str, is_last: bool, is_root: bool) {
            let connector = if is_root {
                ""
            } else if is_last {
                "└── "
            } else {
                "├── "
            };
            let label = if is_root {
                "(root)".to_string()
            } else {
                format!("{:?}", self.edge)
            };
            let handler: String = match self.handler {
                Some(f) => format!("{:p}", f as *const ()),
                None => "".to_string(),
            };

            out.push_str(&format!(
                "{prefix}{connector}{label}  [{:?}, p={}{handler}]\n",
                self.kind, self.priority
            ));

            let child_prefix = if is_root {
                prefix.to_string()
            } else {
                format!("{prefix}{}", if is_last { "    " } else { "│   " })
            };

            let has_special = self.named_or_catch_all.is_some();

            // Static children first
            for (i, child) in self.children.iter().enumerate() {
                let last = !has_special && i + 1 == self.children.len();
                child.write_tree(out, &child_prefix, last, false);
            }

            // The named/catch-all child is always printed last, mirroring lookup order
            // (static first, then named/catch-all)
            if let Some(special) = &self.named_or_catch_all {
                special.write_tree(out, &child_prefix, true, false);
            }
        }

        // Validate radix trie invariants. Returns the number of handlers in this subtree.
        pub fn check_invariants(&self, path: &str, is_root: bool) -> Result<u32, String> {
            let full = format!("{path}{}", self.edge);

            if !is_root && self.edge.is_empty() {
                return Err(format!("empty edge below {path:?}"));
            }
            if !is_root && self.children.is_empty() && self.handler.is_none() {
                return Err(format!("{full:?}: leaf without a handler"));
            }
            if !is_root && self.children.len() == 1 && self.handler.is_none() {
                return Err(format!(
                    "{full:?}: single child, no handler (should be merged)"
                ));
            }

            // siblings must start with distinct bytes
            for (i, a) in self.children.iter().enumerate() {
                for b in &self.children[i + 1..] {
                    if a.edge.as_bytes().first() == b.edge.as_bytes().first() {
                        return Err(format!(
                            "{full:?}: siblings {:?} and {:?} share a first byte",
                            a.edge, b.edge
                        ));
                    }
                }
            }

            let mut handlers = self.handler.is_some() as u32;
            for child in &self.children {
                handlers += child.check_invariants(&full, false)?;
            }

            // with your scheme, priority == number of routes passing through the node
            if self.priority != handlers {
                return Err(format!(
                    "{full:?}: priority {} but {handlers} handlers in subtree",
                    self.priority
                ));
            }
            Ok(handlers)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn handler_one(
            _cache: &mut crate::data_structures::lru_cache::Cache,
            _stream: &mut std::net::TcpStream,
            _params: &super::super::Params,
        ) -> std::io::Result<()> {
            Ok(())
        }

        fn handler_two(
            _cache: &mut crate::data_structures::lru_cache::Cache,
            _stream: &mut std::net::TcpStream,
            _params: &super::super::Params,
        ) -> std::io::Result<()> {
            Ok(())
        }

        #[test]
        fn new_node_is_an_empty_root() {
            let node = Node::new();

            assert!(node.edge.is_empty());
            assert!(node.children.is_empty());
            assert!(node.handler.is_none());
            assert_eq!(node.priority, 0);
            assert_eq!(node.kind, Kind::Root);
        }

        #[test]
        fn inserts_first_route_as_a_handled_child() {
            let mut node = Node::new();

            node.insert("/users", handler_one).unwrap();

            assert_eq!(node.children.len(), 1);
            assert_eq!(node.children[0].children[0].edge, "users");
            assert!(node.children[0].children[0].handler.is_some());
            assert_eq!(node.priority, 1);
        }

        #[test]
        fn inserts_a_route_that_is_a_prefix_of_an_existing_route() {
            let mut node = Node::new();
            node.insert("/users/profile", handler_one).unwrap();

            node.insert("/users", handler_two).unwrap();

            let users = &node.children[0].children[0];
            assert_eq!(users.edge, "users");
            assert!(users.handler.is_some());
            assert_eq!(users.children[0].children[0].edge, "profile");
            assert!(users.children[0].children[0].handler.is_some());
        }

        #[test]
        fn split_wikipedia_tests() {
            let mut node = Node::new();
            // [test]
            node.insert("/test", handler_one).unwrap();
            dbg!(&node.children[0].edge);

            // te[am, st]
            node.insert("/team", handler_two).unwrap();
            dbg!(&node.children[0].edge);

            // te[am, st[er]]
            node.insert("/tester", handler_one).unwrap();
            dbg!(&node.children[0].edge);

            // t[oast, e[am, st[er]]]
            node.insert("/toast", handler_one).unwrap();
            dbg!(&node.children[0].edge);

            node.insert("/", handler_two).unwrap();

            let shared = &node.children[0];
            println!("{}", node.debug_tree());

            let expected: HandlerFn = handler_two;
            assert!(
                shared
                    .handler
                    .is_some_and(|handler| std::ptr::fn_addr_eq(handler, expected))
            );
            assert_eq!(shared.edge, "/");
            assert_eq!(shared.children.len(), 1);

            // root.`/`.`t`
            let shared = &node.children[0].children[0];

            let sh_1 = &shared.children[0];
            let sh_2 = &shared.children[1];

            assert_eq!(sh_1.edge, "e");
            assert_eq!(sh_1.children.len(), 2);

            assert_eq!(sh_2.edge, "oast");
            assert_eq!(sh_2.children.len(), 0);

            // assert_eq!(shared.children[0].edge, "d");
            // assert_eq!(shared.children[1].edge, "st");

            // grand_child
            let gc = &sh_1.children[0];
            let gc2 = &sh_1.children[1];

            assert_eq!(gc.edge, "st");
            assert_eq!(gc2.edge, "am");

            node.insert("dock", handler_two).unwrap();
            node.insert("docker", handler_one).unwrap();

            println!("{}", node.debug_tree());
        }

        #[test]
        fn splits_common_prefixes_into_siblings() {
            let mut node = Node::new();
            node.insert("/toad", handler_one).unwrap();
            dbg!(&node.children[0].edge);

            node.insert("/toast", handler_two).unwrap();
            dbg!(&node.children[0].edge);
            node.insert("/toaster", handler_one).unwrap();
            dbg!(&node.children[0].edge);

            let shared = &node.children[0].children[0];
            assert_eq!(shared.edge, "toa");
            // children are toa[d, st[er]]
            assert_eq!(shared.children.len(), 2);
            assert_eq!(shared.children[0].edge, "d");
            assert_eq!(shared.children[1].edge, "st");

            // grand_child
            let gc = &shared.children[1];
            assert_eq!(gc.children.len(), 1);
            assert_eq!(gc.children[0].edge, "er");

            let expected: HandlerFn = handler_one;
            assert!(
                gc.children[0]
                    .handler
                    .is_some_and(|handler| std::ptr::fn_addr_eq(handler, expected))
            );

            println!("{}", node.debug_tree());
        }

        #[test]
        fn preserves_existing_branches_when_adding_a_new_route() {
            let mut node = Node::new();
            node.insert("/cat", handler_one).unwrap();
            node.insert("/car", handler_two).unwrap();

            node.insert("/dog", handler_one).unwrap();

            assert_eq!(node.children.len(), 1);
            assert_eq!(node.children[0].edge, "/");
            assert_eq!(node.children[0].children[0].edge, "ca");
            assert_eq!(node.children[0].children[1].edge, "dog");
        }

        #[test]
        fn rejects_duplicate_routes_without_replacing_the_handler() {
            let mut node = Node::new();
            node.insert("/users/:userId/orders/:orderId", handler_one)
                .unwrap();
            node.insert("/users", handler_one).unwrap();

            assert!(node.insert("/users", handler_two).is_err());
            let expected: HandlerFn = handler_one;
            // println!("{}", node.debug_tree());
            assert!(
                node.children[0].children[0]
                    .handler
                    .is_some_and(|handler| std::ptr::fn_addr_eq(handler, expected))
            );

            node.insert("/foo/:userId", handler_two).unwrap();
            node.insert("/foo/:userId/orders", handler_two).unwrap();
            node.insert("/users/:userId/orders", handler_one).unwrap();
            node.insert("/foo/bar", handler_two).unwrap();
            // println!("{}", node.debug_tree());
            node.insert("/users/new", handler_two).unwrap();

            node.insert("/users/:userId/settings", handler_one).unwrap();
            node.insert("/assets/*filepath", handler_one).unwrap();

            println!("{}", node.debug_tree());
            // we should first find the `/users/new` then backtrack to the `/users/` Node to get to the correct node.
            // test backtracking logic
            let res = Node::look_up(&node, "/users/new/orders/42abc");
            dbg!(res.unwrap().1);
        }

        #[test]
        fn common_prefix_len_counts_matching_characters() {
            assert_eq!(Node::common_prefix_len("router", "route"), 5);
            assert_eq!(Node::common_prefix_len("same", "same"), 4);
            assert_eq!(Node::common_prefix_len("cat", "dog"), 0);
            assert_eq!(Node::common_prefix_len("café", "cactus"), 2);
        }
    }
}
