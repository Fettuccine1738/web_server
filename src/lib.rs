pub mod data_structures;

pub fn get_mime_type_for_file_extension(file_extension: &str) -> Option<&'static str> {
    let split = file_extension.split(".").collect::<Vec<&str>>();
    get_mime_type(split.last().unwrap_or(&""))
}

/// Returns the MIME type for a given file extension.
pub fn get_mime_type(file_extension: &str) -> Option<&'static str> {
    match file_extension {
        "html" => Some("text/html"),
        "css" => Some("text/css"),
        "js" => Some("application/javascript"),
        "json" => Some("application/json"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

pub mod handler {
    use std::io::{Read, Write};
    use std::{collections::HashMap, fs, net::TcpStream};

    use crate::data_structures::lru_cache::Cache;

    type HandlerFn = fn(&mut Cache, &mut TcpStream) -> std::io::Result<()>;
    static DEFAULT_CACHE_SIZE: usize = 4;
    static HTTP_SUCESS_200: &str = "200 OK";
    pub struct Router {
        routes: HashMap<&'static str, HandlerFn>,
        cache: Cache,
    }

    impl Router {
        pub fn new() -> Self {
            let mut routes: HashMap<&'static str, HandlerFn> = HashMap::new();

            routes.insert("/generate_rand", get_random_under_20);
            routes.insert("/", get_index);
            routes.insert("/cat_pics", get_cat_picture);

            Self {
                routes,
                cache: Cache::new(DEFAULT_CACHE_SIZE),
            }
        }

        pub fn dispatch(&mut self, path: &str, stream: &mut TcpStream) -> std::io::Result<()> {
            match self.routes.get(path) {
                Some(handler) => handler(&mut self.cache, stream),
                None => not_found(stream),
            }
        }
    }

    pub fn get_random_under_20(_cache: &mut Cache, stream: &mut TcpStream) -> std::io::Result<()> {
        todo!()
    }

    pub fn get_cat_picture(cache: &mut Cache, stream: &mut TcpStream) -> std::io::Result<()> {
        let key = "cat_pics";
        let ce = cache.compute_if_absent(key, || {
            let (content, mime_type) = read_file_content("src/server_root/serverroot/cat.jpg")?;
            Ok(Cache::alloc_entry(key, mime_type, &content))
        });

        if let Some(e) = ce {
            respond(stream, HTTP_SUCESS_200, &e.content_type, &e.content)
        } else {
            todo!()
        }
    }

    pub fn get_index(cache: &mut Cache, stream: &mut TcpStream) -> std::io::Result<()> {
        // check cache if it exists else load into cache and
        // return result
        let key = "/";
        // Computes the value of the entry on a cache miss
        let ce = cache.compute_if_absent(key, || {
            let (content, mime) = read_file_content("src/server_root/serverroot/index.html")?;
            Ok(Cache::alloc_entry(key, mime, &content))
        });

        if let Some(e) = ce {
            respond(stream, HTTP_SUCESS_200, &e.content_type, &e.content)
        } else {
            todo!()
        }
    }

    fn not_found(stream: &mut TcpStream) -> std::io::Result<()> {
        respond(stream, "404 Not Found", "text/plain", b"not found")
    }

    fn read_file_content(path: &str) -> Result<(Vec<u8>, &'static str), std::io::Error> {
        let mime_type = super::get_mime_type_for_file_extension(path);
        let mut file = fs::File::open(path)?;
        let mut content: Vec<u8> = vec![];
        file.read_to_end(&mut content)?;
        Ok((content, mime_type.unwrap()))
    }

    fn respond(
        stream: &mut TcpStream,
        status: &str,
        content_type: &str,
        body: &[u8],
    ) -> std::io::Result<()> {
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )?;
        stream.write_all(body)
    }
}
