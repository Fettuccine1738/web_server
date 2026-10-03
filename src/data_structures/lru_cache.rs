use std::collections::HashMap;


///  A cache entry that holds the key, content type, content, timestamp,
///  and (indexes) as pointers to the previous and next entries in the cache.
///
#[derive(Debug, Clone)]
struct CacheEntry {
    key: String,
    ctnt_type: String,
    content: Vec<u8>,
    timestamp: u64,
    prev: Option<usize>,
    next: Option<usize>,
}

/// A simple LRU cache implementation using a vector and a hashmap.
/// The cache is bounded by a maximum size, and when the size is exceeded,
/// the least recently used item is removed.
struct Cache {
    entries: Vec<Option<CacheEntry>>,
    head: Option<usize>,
    tail: Option<usize>,
    map: HashMap<String, usize>, // key -> index into entries
    pub last_refresh: Option<u64>,
}

// extern struct cache_entry *alloc_entry(char *path, char *content_type, void *content, int content_length);
// extern void free_entry(struct cache_entry *entry);
// extern struct cache *cache_create(int max_size, int hashsize);
// extern void cache_free(struct cache *cache);
// extern void cache_put(struct cache *cache, char *path, char *content_type, void *content, int content_length);
// extern struct cache_entry *cache_get(struct cache *cache, char *path);

// #endif

impl Cache {
    pub fn new(size: usize) -> Self {
        Self {
            entries: Vec::with_capacity(size),
            head: None,
            tail: None,
            map: HashMap::with_capacity(size),
            last_refresh: None,
        }
    }

    pub fn put(&mut self, key: String, ctnt_type: String, content: Vec<u8>, timestamp: u64) {
        // updates key if it already exists
        if let Some(&index) = self.map.get(&key) {
            // Update existing entry
            let entry = &mut self.entries[index].as_mut().unwrap();
            entry.ctnt_type = ctnt_type;
            entry.content = content;
            entry.timestamp = timestamp;
            self.move_to_head(index);
        } else {
            // Add new entry
            if self.entries.len() == self.entries.capacity() {
                // Remove least recently used item
                self.remove_eldest();
            }

            let new_entry = CacheEntry {
                key: key.clone(),
                ctnt_type,
                content,
                timestamp,
                prev: None,
                next: None,
            };

            // this is naive (or assumes shifting on removal),  imagine [0, 1, _ , 3]
            // we have index (2) free but we are writing to index 3
            let new_index = self.find_free_index();
            self.entries[new_index] = Some(new_entry);
            self.map.insert(key, new_index);
            self.move_to_head(new_index);
        }
    }

    fn find_free_index(&self) -> usize {
        for i in 0..self.entries.capacity() {
            if self.entries.get(i).is_none() {
                return i;
            }
        }
        self.entries.len()
    }

    pub fn move_to_head(&mut self, index: usize) {
        if self.head.is_none() {
            // we are empty
            self.tail = Some(index);
            self.head = Some(index);
            return;
        }

        let old_head = self.head.unwrap();
        if old_head == index {
            return;
        }

        // we need to detach the candidate node's neighbors  and then reattach it to the head
        let ce = self.entries[index].as_ref().unwrap();
        let (prev, next) = (ce.prev, ce.next);

        // detach from neighbors
        if let Some(p) = prev {
            self.entries[p].as_mut().unwrap().next = next;
        }
        if let Some(n) = next {
            self.entries[n].as_mut().unwrap().prev = prev;
        } else { // no next node so we prev must be the tail
            self.tail = prev;
        }

        self.entries[old_head].as_mut().unwrap().prev = Some(index);
        self.head = Some(index);
        self.entries[index].as_mut().unwrap().next = Some(old_head);
    }

    pub fn remove_eldest(&mut self) -> Option<CacheEntry> {
        if let Some(tail) = self.tail {
            let ce: CacheEntry = self.entries[tail].as_ref().unwrap().clone(); 
            self.map.remove(&ce.key);
            self.tail = ce.prev;

            // break links
            if let Some(node) = self.tail {
                self.entries[node].as_mut().unwrap().next = None;
            } else {
                self.head = None;
            }
            Some(ce)
        } else {
            self.head = None; // feels weird here 
            None
        }
    }

    pub fn get(&mut self, key: &str) -> Option<&CacheEntry> {
        let index = *self.map.get(key)?;
        self.move_to_head(index);
        self.entries[index].as_ref()
    }

    pub fn get_or_with_callback<F>(&mut self, f: F) -> Option<&CacheEntry>
    where
        F: FnOnce() -> Result<CacheEntry, std::io::Error>,
    {
        todo!()
    }
}


#[cfg(test)]
mod tests {
    use super::{Cache, CacheEntry};

    fn entry(key: &str, content: &[u8], timestamp: u64) -> CacheEntry {
        CacheEntry {
            key: key.to_owned(),
            ctnt_type: "text/plain".to_owned(),
            content: content.to_vec(),
            timestamp,
            prev: None,
            next: None,
        }
    }

    #[test]
    fn new_cache_is_empty() {
        let mut cache = Cache::new(2);

        assert!(cache.get("missing").is_none());
        assert_eq!(cache.last_refresh, None);
        assert_eq!(cache.head, None);
        assert_eq!(cache.tail, None);
    }

    #[test]
    fn put_and_get_returns_entry_metadata() {
        let mut cache = Cache::new(2);

        cache.put("index.html".into(), "text/html".into(), b"hello".to_vec(), 42);

        let value = cache.get("index.html").expect("entry should be cached");
        assert_eq!(value.key, "index.html");
        assert_eq!(value.ctnt_type, "text/html");
        assert_eq!(value.content, b"hello");
        assert_eq!(value.timestamp, 42);
    }

    #[test]
    fn putting_existing_key_updates_entry_without_growing_cache() {
        let mut cache = Cache::new(2);
        cache.put("page".into(), "text/plain".into(), b"old".to_vec(), 1);

        cache.put("page".into(), "text/html".into(), b"new".to_vec(), 2);

        let value = cache.get("page").expect("entry should remain cached");
        assert_eq!(value.ctnt_type, "text/html");
        assert_eq!(value.content, b"new");
        assert_eq!(value.timestamp, 2);
        assert_eq!(cache.entries.len(), 1);
    }

    #[test]
    fn inserting_over_capacity_evicts_least_recently_used_entry() {
        let mut cache = Cache::new(2);
        cache.put("old".into(), "text/plain".into(), vec![1], 1);
        cache.put("new".into(), "text/plain".into(), vec![2], 2);
        cache.put("latest".into(), "text/plain".into(), vec![3], 3);

        assert!(cache.get("old").is_none());
        assert_eq!(cache.get("new").expect("new should remain").content, vec![2]);
        assert_eq!(
            cache.get("latest").expect("latest should be cached").content,
            vec![3]
        );
    }

    #[test]
    fn callback_result_is_cached_and_callback_errors_are_not_cached() {
        let mut cache = Cache::new(2);

        let loaded = cache.get_or_with_callback(|| Ok(entry("loaded", b"data", 7)));
        assert_eq!(loaded.expect("callback entry should be returned").content, b"data");
        assert!(cache
            .get_or_with_callback(|| Err(std::io::Error::other("load failed")))
            .is_none());
        assert!(cache.get("missing").is_none());
    }
}
