use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
};

use web_server::handler::Router;

pub fn handle_connection(mut stream: TcpStream) {
    let mut router = Router::new();
    let buf_read = BufReader::new(&stream);
    let request: Vec<String> = buf_read
        .lines()
        .map(|res| res.unwrap())
        .take_while(|line| !line.is_empty())
        .collect();
    println!("Request: {request:#?}");

    // let response = "HTTP/1.1 200 OK \r\n\r\n";
    // stream.write_all(response.as_bytes()).unwrap()
    if request[0].starts_with("GET") {
        let mut tokens = request[0].split_whitespace();
        dbg!(&tokens);
        tokens.next(); // waste GET
        let method_request = tokens.next().unwrap();
        router
            .dispatch(method_request, &mut stream)
            .expect("Some error ");
    }
}

fn main() {
    println!("Hello, world!");
    // address is the form `IPAddress:PortNum`
    let listener: TcpListener = TcpListener::bind("127.0.0.1:7878").unwrap();

    for stream in listener.incoming() {
        let stream = stream.unwrap();
        println!("Connection established");
        let _ = handle_connection(stream);
    }
}
