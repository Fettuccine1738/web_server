#![allow(dead_code)]
use crate::data_structures::lru_cache::Cache;
use std::net::TcpStream;

pub struct Params<'uri> {
    pairs: Vec<(&'static str, &'uri str)>,
}

pub struct Request<'uri> {
    method: &'uri str,
    path: &'uri str,
    params: Params<'uri>,
}

type HandlerFn = fn(&mut Cache, &mut TcpStream, &Params) -> std::io::Result<()>;

pub mod node {
    use crate::data_structures::radix::HandlerFn;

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

    #[derive(Default)]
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

    // impl std::fmt::Debug for Node  {
    //     fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    //         println!(self.debug_tree())
    //     }
    // }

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

        pub fn is_leaf(&self) -> bool {
            self.children.is_empty()
        }

        fn is_named(segment: &str) -> bool {
            segment.starts_with("/:") || segment.chars().next() == Some(':')
        }

        fn create_node_kind(edge: &str) -> Kind {
            let call_idx = edge.find("*");
            // this is to prevent splitting a catch all path with
            // important `/` path sep e.g foo/*filepath/file.html
            if call_idx.is_some() {
                return Kind::CatchAll;
            }

            let segments: Vec<&str> = edge.split("/").collect();
            match segments.last() {
                Some(segment) => {
                    if Self::is_named(segment) {
                        return Kind::Named;
                    } else if segment.starts_with("*") {
                        // * We reject catch all routes with characters following the `*`
                        eprintln!("found a catachall");
                        return Kind::CatchAll;
                    }
                    Kind::Static
                }
                None => Kind::Static,
            }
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

            // if route is named
            // if Self::is_named(route) {
            //     let sep_idx = match route.find("/") {
            //         Some(idx) => idx,
            //         None => route.len(),
            //     };

            //     let (val, suffix) = route.split_at(sep_idx);

            //     if !suffix.is_empty() {
            //         self.insert_helper(suffix, handler)?;
            //     }
            // }

            // else if it's a catch all

            // else static node.

            let first = route.chars().next();
            match self
                .children
                .iter()
                .position(|c| c.edge.chars().next() == first)
            {
                // ? CASE V: No child shares a first char: new leaf.
                None => self.children.push(Node::leaf(route, handler)),

                Some(i) => {
                    let child = &mut self.children[i];
                    let common = Self::common_prefix_len(&child.edge, route);

                    // Route diverges inside the child's edge: split it first.
                    // III: childs has an handler: team,(test) -> split it into team and handler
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

        fn insert_helper(&mut self, route: &str, handler: HandlerFn) -> Result<(), InsertionError> {
            let first = route.chars().next();
            match self
                .children
                .iter()
                .position(|c| c.edge.chars().next() == first)
            {
                // ? CASE V: No child shares a first char: new leaf.
                None => self.children.push(Node::leaf(route, handler)),

                Some(i) => {
                    let child = &mut self.children[i];
                    let common = Self::common_prefix_len(&child.edge, route);

                    // Route diverges inside the child's edge: split it first.
                    // III: childs has an handler: team,(test) -> split it into team and handler
                    // Diverge in the middle.
                    if common < child.edge.len() {
                        child.split(common);
                    }
                    child.insert_below(&route[common..], handler)?;
                }
            }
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

        fn leaf(edge: &str, handler: HandlerFn) -> Node {
            // we want to separate  segements to allow chaining nodes with their respective kinds
            // ? Example: In a fresh trie, `users/:userId/orders` would be registered as a Static Node
            // ? when we really want a `users(static)`, `/(static)`, `:userId` (named), `orders` (static)
            let mut child: Option<Node> = None;
            let mut label = edge;
            let mut handle: Option<HandlerFn> = Some(handler);

            loop {
                // extract the `/` segment into a static node
                if label.ends_with("/") {
                    label = label.trim_suffix("/");
                    let mut static_node = Node {
                        edge: "/".to_string(),
                        priority: 1,
                        kind: Kind::Static,
                        children: vec![],
                        named_or_catch_all: None,
                        handler: handle.take(),
                    };

                    match child.take() {
                        Some(node) => {
                            if node.kind == Kind::CatchAll || node.kind == Kind::Named {
                                static_node.named_or_catch_all = Some(Box::new(node));
                            } else {
                                static_node.children.push(node);
                            }
                        }
                        None => (),
                    }
                    child = Some(static_node);
                    continue;
                }
                // iterate from the end, because each segment is the parent of the following segments
                match label.find("*") {
                    // catch all index, is matched first
                    Some(call_idx) => {
                        let (prefix, suffix) = label.split_at(call_idx);
                        label = prefix;
                        let mut catch_all_node = Node {
                            edge: suffix.to_string(),
                            // * Priority is the number of handlers reachable through this node, we know
                            // * this is 1, because the single handler in the function is what we are working with
                            priority: 1,
                            kind: Kind::CatchAll,
                            children: vec![],
                            named_or_catch_all: None,
                            handler: handle.take(),
                        };

                        let old_child = child.take();
                        match old_child {
                            Some(node) => {
                                if node.kind == Kind::CatchAll || node.kind == Kind::Named {
                                    catch_all_node.named_or_catch_all = Some(Box::new(node));
                                } else {
                                    catch_all_node.children.push(node);
                                }
                            }
                            None => (),
                        }
                        child = Some(catch_all_node);
                    }
                    None => {
                        // find the right most / and split it into
                        let slash_idx = label.rfind("/");
                        match slash_idx {
                            Some(i) => {
                                // * we split at i + 1, because we do not want the edge to this node to take the `/`
                                // * `/` is dealt with as a static Node.
                                let (prefix, suffix) = label.split_at(i + 1);
                                label = prefix;
                                let mut new_child = Node {
                                    edge: suffix.to_string(),
                                    priority: 1,
                                    kind: Self::create_node_kind(suffix),
                                    children: vec![],
                                    named_or_catch_all: None,
                                    handler: handle.take(),
                                };

                                match child.take() {
                                    Some(node) => {
                                        if node.kind == Kind::CatchAll || node.kind == Kind::Named {
                                            new_child.named_or_catch_all = Some(Box::new(node));
                                        } else {
                                            new_child.children.push(node);
                                        }
                                    }
                                    None => (),
                                }
                                child = Some(new_child);
                            }
                            // we have extracted every possible segment
                            None => break,
                        }
                    }
                }
            }

            // child must exist, so we are correct to unwrap / panic if child is not found
            child.unwrap()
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
            assert_eq!(node.children[0].edge, "/users");
            assert!(node.children[0].handler.is_some());
            assert_eq!(node.priority, 1);
        }

        #[test]
        fn inserts_a_route_that_is_a_prefix_of_an_existing_route() {
            let mut node = Node::new();
            node.insert("/users/profile", handler_one).unwrap();

            node.insert("/users", handler_two).unwrap();

            let users = &node.children[0];
            assert_eq!(users.edge, "/users");
            assert!(users.handler.is_some());
            assert_eq!(users.children[0].edge, "/profile");
            assert!(users.children[0].handler.is_some());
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

            let shared = &node.children[0];
            assert_eq!(shared.edge, "/toa");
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
            println!("{}", node.debug_tree());
            assert!(
                node.children[0].children[0]
                    .handler
                    .is_some_and(|handler| std::ptr::fn_addr_eq(handler, expected))
            );

            node.insert("/foo/:userId", handler_two).unwrap();
            node.insert("/foo/:userId/orders", handler_two).unwrap();
            node.insert("/users/:userId/orders", handler_one).unwrap();
            node.insert("/foo/bar", handler_two).unwrap();
            node.insert("/users/new", handler_two).unwrap();
            node.insert("/users/:userId/orders/:orderId", handler_one)
                .unwrap();
            node.insert("/users/:userId/settings", handler_one).unwrap();
            node.insert("/assets/*filepath", handler_one).unwrap();

            println!("{}", node.debug_tree());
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
