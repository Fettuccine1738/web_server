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

    #[derive(Debug, PartialEq, Eq)]
    pub enum Kind {
        Root,
        Named,
        CatchAll,
        Static,
    }

    struct Node {
        edge: Vec<u8>,
        priority: u32,
        kind: Kind,
        children: Vec<Node>,
        handler: Option<HandlerFn>,
    }

    impl Node {
        pub fn new() -> Self {
            Self {
                edge: Vec::new(),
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
            route: &'static [u8],
            handler: HandlerFn,
        ) -> Result<(), InsertionError> {
            self.insert_remaining(route, handler)
        }

        fn insert_remaining(
            &mut self,
            route: &[u8],
            handler: HandlerFn,
        ) -> Result<(), InsertionError> {
            self.priority += 1;

            if route.is_empty() {
                if self.handler.is_some() {
                    return Err(InsertionError);
                }
                self.handler = Some(handler);
                return Ok(());
            }

            if self.edge.is_empty() {
                if let Some(child) = self
                    .children
                    .iter_mut()
                    .find(|child| child.edge.first() == route.first())
                {
                    return child.insert_remaining(route, handler);
                }

                self.children.push(Node {
                    edge: route.to_vec(),
                    priority: 1,
                    kind: Kind::Static,
                    children: Vec::new(),
                    handler: Some(handler),
                });
                return Ok(());
            }

            let common_len = self
                .edge
                .iter()
                .zip(route)
                .take_while(|(left, right)| left == right)
                .count();

            if common_len == self.edge.len() {
                return self.insert_remaining(&route[common_len..], handler);
            }

            let old_child = Node {
                edge: self.edge[common_len..].to_vec(),
                priority: self.priority - 1,
                kind: std::mem::replace(&mut self.kind, Kind::Static),
                children: std::mem::take(&mut self.children),
                handler: self.handler.take(),
            };

            self.edge.truncate(common_len);
            self.children = vec![old_child];

            if route.len() == common_len {
                self.handler = Some(handler);
                return Ok(());
            }

            self.children.push(Node {
                edge: route[common_len..].to_vec(),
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

            node.insert(b"/users", handler_one).unwrap();

            assert_eq!(node.children.len(), 1);
            assert_eq!(node.children[0].edge, b"/users");
            assert!(node.children[0].handler.is_some());
            assert_eq!(node.priority, 1);
        }

        #[test]
        fn inserts_a_route_that_is_a_prefix_of_an_existing_route() {
            let mut node = Node::new();
            node.insert(b"/users/profile", handler_one).unwrap();

            node.insert(b"/users", handler_two).unwrap();

            let users = &node.children[0];
            assert_eq!(users.edge, b"/users");
            assert!(users.handler.is_some());
            assert_eq!(users.children[0].edge, b"/profile");
            assert!(users.children[0].handler.is_some());
        }

        #[test]
        fn splits_common_prefixes_into_siblings() {
            let mut node = Node::new();
            node.insert(b"/cat", handler_one).unwrap();

            node.insert(b"/car", handler_two).unwrap();

            let shared = &node.children[0];
            assert_eq!(shared.edge, b"/ca");
            assert_eq!(shared.children.len(), 2);
            assert_eq!(shared.children[0].edge, b"t");
            assert_eq!(shared.children[1].edge, b"r");
        }

        #[test]
        fn preserves_existing_branches_when_adding_a_new_route() {
            let mut node = Node::new();
            node.insert(b"/cat", handler_one).unwrap();
            node.insert(b"/car", handler_two).unwrap();

            node.insert(b"/dog", handler_one).unwrap();

            assert_eq!(node.children.len(), 1);
            assert_eq!(node.children[0].edge, b"/");
            assert_eq!(node.children[0].children[0].edge, b"ca");
            assert_eq!(node.children[0].children[1].edge, b"dog");
        }

        #[test]
        fn rejects_duplicate_routes_without_replacing_the_handler() {
            let mut node = Node::new();
            node.insert(b"/users", handler_one).unwrap();

            assert!(node.insert(b"/users", handler_two).is_err());
            let expected: HandlerFn = handler_one;
            assert!(node.children[0]
                .handler
                .is_some_and(|handler| std::ptr::fn_addr_eq(handler, expected)));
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
