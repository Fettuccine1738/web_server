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
    use std::fmt::Display;

    use crate::data_structures::radix::HandlerFn;

    #[derive(Debug)]
    pub struct InsertionError;

    #[derive(Debug, PartialEq, Eq)]
    pub enum Kind {
        Root,
        Named,
        CatchAll,
        Static,
    }

    struct Node {
        // edge gives us the necessary char sequence to get to a node
        // when searching the children, we have to check if the edge matches
        // the current uri path.
        // Root Node is always empty:: 
        edge: String,
        priority: u32,
        kind: Kind,
        children: Vec<Node>,
        handler: Option<HandlerFn>,
    }

    impl Display for Node {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            todo!()
        }
    }

    impl Node {
        pub fn new() -> Self {
            Self {
                edge: String::new(),
                priority: 0,
                kind: Kind::Root,
                children: Vec::new(),
                handler: None,
            }
        }

        pub fn is_leaf(&self) -> bool {
            self.children.is_empty()
        }

        pub fn insert(
            &mut self,
            route: &'static str,
            handler: HandlerFn,
        ) -> Result<(), InsertionError> {
            self.insert_recurse(route, handler)
        }

        /// `route` is expected to be Ascii, because we index using chars 
        /// and not bytes. See Rusts Chars vs Bytes.
        fn insert_recurse(
            &mut self,
            route: &str,
            handler: HandlerFn,
        ) -> Result<(), InsertionError> {
            if route.is_empty() {
                // reject empty routes with handlers
                if self.handler.is_some() {
                    return Err(InsertionError);
                }
                self.handler = Some(handler);
                return Ok(());
            }

            self.priority += 1;

            // ?  I: Insertion at root, when children is empty or no matches exist
            if self.edge.is_empty() {
                if let Some(child) = self
                    .children
                    .iter_mut()
                    // really annoying to get first char in rust
                    .find(|child| child.edge.chars().next() == route.chars().next())
                {
                    return child.insert_recurse(route, handler);
                }

                self.children.push(Node {
                    edge: route.to_owned(),
                    priority: 1,
                    kind: Kind::Static,
                    children: Vec::new(),
                    handler: Some(handler),
                });
                return Ok(());
            }

            let common_len = self
                .edge
                .chars()
                .zip(route.chars())
                .take_while(|(left, right)| left == right)
                .count();

            let suffix = &route[common_len..];

            // ?  II: edge of current node is a prefix of the input BUGBUG.
            // advance to children, if current word is a prefix of route
            if common_len == self.edge.len() {
                if common_len == route.len() {
                    self.priority -= 1; // ! This is unlikely to be correct, allowable for now
                    // reject duplicates, this is fine because routes are registered once at compile time
                    return Err(InsertionError);
                }

                if let Some(child) = self
                    .children
                    .iter_mut()
                    .find(|child| child.edge.chars().next() == suffix.chars().next())
                {
                    return child.insert_recurse(suffix, handler);
                }

                // * if no matching child is found, add to children
                self.children.push(Node {
                    edge: suffix.to_owned(),
                    priority: 1,
                    kind: Kind::Static,
                    children: Vec::new(),
                    handler: Some(handler),
                });

                return Ok(());
            }

            // ! We are extracting this node before determining if we actually
            // ! need to.
            let old_child = Node {
                edge: self.edge[common_len..].to_owned(),
                priority: self.priority - 1,
                kind: std::mem::replace(&mut self.kind, Kind::Static),
                children: std::mem::take(&mut self.children), // empties out current node's children
                handler: self.handler.take(),
            };

            // ? III: outgoing edge already exists and needs to be splitted into two
            // ? e.g [team] (test) -> te[am, st]
            if common_len < self.edge.len() && common_len < route.len() {
                self.edge.truncate(common_len);
                self.children = vec![old_child];

                // push the route's suffix
                self.children.push(Node {
                    edge: suffix.to_owned(),
                    priority: 1,
                    kind: Kind::Static,
                    children: Vec::new(),
                    handler: Some(handler),
                });

                return Ok(());
            }

            // ? IV: toa[st[er], d]
            // * this case, route becomes a parent of this node
            if common_len == route.len() {
                self.edge.truncate(common_len);
                // handler is stored compared to CASE III; where we just extract the common prefix to a parent node
                // and the suffixes and their handlers to the children
                self.handler = Some(handler);
                self.children = vec![old_child];
                return Ok(());
            }

            // ? V: Simple extension of the node
            self.children.push(Node {
                edge: suffix.to_owned(),
                priority: 1,
                kind: Kind::Static,
                children: Vec::new(),
                handler: Some(handler),
            });

            Ok(())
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
            let handler = if self.handler.is_some() { " ƒ" } else { "" };

            out.push_str(&format!(
                "{prefix}{connector}{label}  [{:?}, p={}{handler}]\n",
                self.kind, self.priority
            ));

            let child_prefix = if is_root {
                prefix.to_string()
            } else {
                format!("{prefix}{}", if is_last { "    " } else { "│   " })
            };

            for (i, child) in self.children.iter().enumerate() {
                child.write_tree(out, &child_prefix, i + 1 == self.children.len(), false);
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

            let shared = &node.children[0];
            assert_eq!(shared.edge, "/t");
            assert_eq!(shared.children.len(), 2);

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
            node.insert("/users", handler_one).unwrap();

            assert!(node.insert("/users", handler_two).is_err());
            let expected: HandlerFn = handler_one;
            assert!(
                node.children[0]
                    .handler
                    .is_some_and(|handler| std::ptr::fn_addr_eq(handler, expected))
            );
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
