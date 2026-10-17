use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn get_time_stamp() -> u128 {
    let st = SystemTime::now();
    st.duration_since(UNIX_EPOCH)
        .expect("time should move forward")
        .as_millis()
}

///  A cache entry that holds the key, content type, content, timestamp,
///  and (indexes) as pointers to the previous and next entries in the cache.
///
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct CacheEntry {
    key: String,
    pub content_type: String,
    pub content: Vec<u8>,
    pub timestamp: u128,
    prev: Option<usize>,
    next: Option<usize>,
}

/// A simple LRU cache implementation using a vector and a hashmap.
/// The cache is bounded by a maximum size, and when the size is exceeded,
/// the least recently used item is removed.
pub struct Cache {
    // NOTE: we could prevent the cache from growing by making this
    // a Box<[Opt<CacheEntry>]>
    entries: Vec<Option<CacheEntry>>,
    // safe to expose these as Option<usize> because they are
    // indexes into the entries vector
    pub head: Option<usize>,
    pub tail: Option<usize>,
    map: HashMap<String, usize>, // key -> index into entries
    pub last_refresh: Option<u128>,
    // we need to track the actual length of the cache because
    // we are using a vector with reserved capacity, initialized with None values,
    //  so the length of the vector is not the same as the number of entries in the cache.
    actual_len: usize,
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
        let mut entries: Vec<Option<CacheEntry>> = Vec::with_capacity(size);
        entries.resize_with(size, || None);

        Self {
            entries,
            head: None,
            tail: None,
            map: HashMap::with_capacity(size),
            last_refresh: None,
            actual_len: 0usize,
        }
    }

    pub fn get_actual_len(&self) -> usize {
        self.actual_len
    }

    // extern struct cache_entry *alloc_entry(char *path, char *content_type, void *content, int content_length);
    pub fn alloc_entry(path: &str, content_type: &str, content: &[u8]) -> CacheEntry {
        CacheEntry {
            key: path.to_string(),
            content_type: content_type.to_string(),
            content: content.to_owned(),
            prev: None,
            next: None,
            timestamp: 0, // TODO: correctly set this
        }
    }

    // Source - https://stackoverflow.com/a/44378174
    // Posted by Shepmaster, modified by community. See post 'Timeline' for change history
    // Retrieved 2026-10-17, License - CC BY-SA 4.0

    pub fn put(&mut self, key: String, content_type: String, content: Vec<u8>) {
        // updates key if it already exists
        if let Some(&index) = self.map.get(&key) {
            let entry = &mut self.entries[index].as_mut().unwrap();
            entry.content_type = content_type;
            entry.content = content;
            entry.timestamp = get_time_stamp();
            self.move_to_head(index);
        } else {
            // Add new entry
            if self.actual_len == self.entries.capacity() {
                // Remove least recently used item
                self.remove_eldest();
            }

            let new_entry = CacheEntry {
                key: key.clone(),
                content_type,
                content,
                timestamp: get_time_stamp(),
                prev: None,
                next: None,
            };

            // this is naive (or assumes shifting on removal),  imagine [0, 1, _ , 3]
            // we have index (2) free but we are writing to index 3
            let new_index = self.find_free_index();
            // ! reserved capacity is not the same as len, so we need to ensure we have a free slot
            self.entries[new_index] = Some(new_entry);
            self.map.insert(key, new_index);
            self.move_to_head(new_index);
            self.actual_len += 1;
        }
    }

    /// WARN: cautious when using this function, it may return
    /// len which is an invalid index
    fn find_free_index(&self) -> usize {
        for i in 0..self.entries.capacity() {
            // ! this is wrong, we are checking a Some(None) value
            // if self.entries.get(i).is_none() {
            //     return i;
            // }
            if self.entries[i].is_none() {
                return i;
            }
        }
        self.entries.len()
    }

    pub fn move_to_head(&mut self, index: usize) {
        if self.head.is_none() {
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
        }
        if self.tail.unwrap() == index {
            self.tail = prev;
        }

        self.entries[old_head].as_mut().unwrap().prev = Some(index);
        self.head = Some(index);
        self.entries[index].as_mut().unwrap().next = Some(old_head);
    }

    pub fn remove_eldest(&mut self) -> Option<CacheEntry> {
        if let Some(tail) = self.tail {
            let ce: CacheEntry = self.entries[tail].take().unwrap();
            self.map.remove(&ce.key);
            self.tail = ce.prev;

            // break links
            if let Some(node) = self.tail {
                self.entries[node].as_mut().unwrap().next = None;
            } else {
                self.head = None;
            }
            self.actual_len -= 1;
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

    pub fn compute_if_absent<F>(&mut self, key: &str, f: F) -> Option<&CacheEntry>
    where
        F: FnOnce() -> Result<CacheEntry, std::io::Error>,
    {
        if self.map.contains_key(key) {
            self.get(key)
        } else {
            let entry = f().ok()?;
            self.put(
                entry.key.clone(),
                entry.content_type.clone(),
                entry.content.clone(),
            );
            let index = *self.map.get(&entry.key).unwrap();
            self.entries[index].as_ref()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.head.is_none()
    }

    // iterator helpers
    pub fn into_iter(self) -> IntoIterCache {
        IntoIterCache(self)
    }

    pub fn iter(&self) -> Iter<'_> {
        Iter {
            entries: &self.entries,
            next_idx: self.head,
        }
    }
}

/// Iterator that traverserses in order of Most Recently Used to Least Recently Used (head to tail)
pub struct IntoIterCache(Cache);

impl Iterator for IntoIterCache {
    type Item = CacheEntry;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.head.and_then(|head| {
            // NOTE: we are taking the entry out of the vector, the inner cache object's head and tail may point
            // point to indexes that are now None, but using flatmap we avoid panics and return None immediately,
            // Head and tail retain stale indices, but the next call to next() will return None and the iterator will end gracefully.
            let ce = self.0.entries[head].take();
            if let Some(old_head) = ce.as_ref() {
                self.0.head = (*old_head).next;

                if let Some(new_head) = self.0.head {
                    self.0.entries[new_head]
                        .as_mut()
                        .expect("Expected entry")
                        .prev = None;
                } else {
                    self.0.tail = None;
                }
            }
            self.0.actual_len -= 1;
            ce
        })
    }
}

impl DoubleEndedIterator for IntoIterCache {
    fn next_back(&mut self) -> Option<Self::Item> {
        let tail = self.0.tail?;
        let te = self.0.entries[tail].take()?;

        self.0.tail = te.prev;
        self.0.actual_len -= 1;

        if let Some(new_tail) = self.0.tail {
            self.0.entries[new_tail]
                .as_mut()
                .expect("Expected entry")
                .next = None;
        } else {
            self.0.head = None;
        }
        Some(te)
    }
}

pub struct Iter<'a> {
    entries: &'a [Option<CacheEntry>],
    next_idx: Option<usize>,
}

impl<'a> Iterator for Iter<'a> {
    type Item = &'a CacheEntry;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_idx.and_then(|idx| {
            let ce = self.entries[idx].as_ref();
            if let Some(entry) = ce {
                self.next_idx = entry.next;
            }
            ce
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Cache, CacheEntry, get_time_stamp};

    fn entry(key: &str, content: &[u8], timestamp: u64) -> CacheEntry {
        CacheEntry {
            key: key.to_owned(),
            content_type: "text/plain".to_owned(),
            content: content.to_vec(),
            timestamp: get_time_stamp(),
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

        cache.put("index.html".into(), "text/html".into(), b"hello".to_vec());

        let value = cache.get("index.html").expect("entry should be cached");
        assert_eq!(value.key, "index.html");
        assert_eq!(value.content_type, "text/html");
        assert_eq!(value.content, b"hello");
        // assert_eq!(value.timestamp, 42);
    }

    #[test]
    fn putting_existing_key_updates_entry_without_growing_cache() {
        let mut cache = Cache::new(2);
        cache.put("page".into(), "text/plain".into(), b"old".to_vec());

        cache.put("page".into(), "text/html".into(), b"new".to_vec());

        let value = cache.get("page").expect("entry should remain cached");
        assert_eq!(value.content_type, "text/html");
        assert_eq!(value.content, b"new");
        assert_eq!(cache.get_actual_len(), 1);
    }

    #[test]
    fn inserting_over_capacity_evicts_least_recently_used_entry() {
        let mut cache = Cache::new(2);
        cache.put("old".into(), "text/plain".into(), vec![1]);
        assert_eq!(cache.head, Some(0));
        assert_eq!(cache.tail, Some(0));

        cache.put("new".into(), "text/plain".into(), vec![2]);
        assert_eq!(cache.head, Some(1)); // next free index is 1
        assert_eq!(cache.tail, Some(0));

        cache.put("latest".into(), "text/plain".into(), vec![3]);
        // eviction of "old" should have happened,
        // and "new" should be the tail, "latest" should be the head
        assert_eq!(cache.head, Some(0));
        assert_eq!(cache.tail, Some(1));

        assert!(cache.get("old").is_none());
        assert_eq!(
            cache.get("new").expect("new should remain").content,
            vec![2]
        );
        assert_eq!(
            cache
                .get("latest")
                .expect("latest should be cached")
                .content,
            vec![3]
        );
    }

    #[test]
    fn compute_if_absent_caches_successful_results_but_not_errors() {
        use std::cell::Cell;

        let mut cache = Cache::new(2);
        let callback_calls = Cell::new(0);

        {
            let value = cache
                .compute_if_absent("callback", || {
                    callback_calls.set(callback_calls.get() + 1);

                    Ok(entry("callback", b"data", 123))
                })
                .expect("successful callback result should be returned");

            assert_eq!(value.key, "callback");
            assert_eq!(value.content, b"data");
        }

        assert_eq!(callback_calls.get(), 1);

        {
            let value = cache
                .compute_if_absent("callback", || {
                    callback_calls.set(callback_calls.get() + 1);

                    Ok(entry("callback", b"new data", 456))
                })
                .expect("cached entry should be returned");

            assert_eq!(value.content, b"data");
        }

        assert_eq!(
            callback_calls.get(),
            1,
            "callback should not run when the key is already cached"
        );

        let failed =
            cache.compute_if_absent("missing", || Err(std::io::Error::other("load failed")));

        assert!(failed.is_none());
        assert!(cache.get("missing").is_none());
    }

    #[test]
    fn iter_walks_from_most_recently_used_to_least_recently_used() {
        let mut cache = Cache::new(3);
        cache.put("oldest".into(), "text/plain".into(), vec![1]);
        cache.put("middle".into(), "text/plain".into(), vec![2]);
        cache.put("newest".into(), "text/plain".into(), vec![3]);

        let keys: Vec<&str> = cache.iter().map(|entry| entry.key.as_str()).collect();

        assert_eq!(keys, ["newest", "middle", "oldest"]);
    }

    #[test]
    fn iter_on_empty_cache_returns_no_entries() {
        let cache = Cache::new(3);

        assert_eq!(cache.iter().count(), 0);
    }

    #[test]
    fn into_iter_consumes_entries_from_most_recently_used_to_least_recently_used() {
        let mut cache = Cache::new(3);
        cache.put("oldest".into(), "text/plain".into(), vec![1]);
        cache.put("middle".into(), "text/plain".into(), vec![2]);
        cache.put("newest".into(), "text/plain".into(), vec![3]);

        let keys: Vec<String> = cache.into_iter().map(|entry| entry.key).collect();

        assert_eq!(keys, ["newest", "middle", "oldest"]);
    }

    #[test]
    fn into_iter_next_back_walks_from_least_recently_used_to_most_recently_used() {
        let mut cache = Cache::new(3);
        cache.put("oldest".into(), "text/plain".into(), vec![1]);
        cache.put("middle".into(), "text/plain".into(), vec![2]);
        cache.put("newest".into(), "text/plain".into(), vec![3]);

        let mut iter = cache.into_iter();

        assert_eq!(
            iter.next_back().map(|entry| entry.key),
            Some("oldest".into())
        );
        assert_eq!(
            iter.next_back().map(|entry| entry.key),
            Some("middle".into())
        );
        assert_eq!(
            iter.next_back().map(|entry| entry.key),
            Some("newest".into())
        );
        assert_eq!(iter.next_back(), None);
    }

    #[test]
    fn into_iter_supports_mixed_front_and_back_iteration() {
        let mut cache = Cache::new(3);
        cache.put("oldest".into(), "text/plain".into(), vec![1]);
        cache.put("middle".into(), "text/plain".into(), vec![2]);
        cache.put("newest".into(), "text/plain".into(), vec![3]);

        let mut iter = cache.into_iter();

        assert_eq!(iter.next().map(|entry| entry.key), Some("newest".into()));
        assert_eq!(
            iter.next_back().map(|entry| entry.key),
            Some("oldest".into())
        );
        assert_eq!(iter.next().map(|entry| entry.key), Some("middle".into()));

        assert_eq!(iter.next(), None);
        assert_eq!(iter.next_back(), None);
    }

    #[test]
    fn into_iter_does_not_return_the_same_entry_twice_when_front_and_back_meet() {
        let mut cache = Cache::new(2);
        cache.put("oldest".into(), "text/plain".into(), vec![1]);
        cache.put("newest".into(), "text/plain".into(), vec![2]);

        let mut iter = cache.into_iter();

        assert_eq!(iter.next().map(|entry| entry.key), Some("newest".into()));
        assert_eq!(
            iter.next_back().map(|entry| entry.key),
            Some("oldest".into())
        );
        assert_eq!(iter.next(), None);
        assert_eq!(iter.next_back(), None);
    }
}
