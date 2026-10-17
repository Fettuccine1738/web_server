use std::vec;

pub struct BitSet {
    qwords: Vec<u64>,
}

impl BitSet {
    pub fn new(count: usize) -> Self {
        Self {
            // if count < 64, use at least 64 else closest multiple of 64
            qwords: vec![0; count.div_ceil(64)],
        }
    }

    pub fn set(&mut self, i: usize) {
        self.qwords[i / 64] |= 1 << (i % 64);
    }

    // returns true if  bit is set
    pub fn get(&self, i: usize) -> bool {
        self.qwords[i / 64] & (1u64 << (i % 64)) != 0
    }

    pub fn clear(&mut self, i: usize) {
        //      1011
        // 0010=1101
        //      1001
        self.qwords[i / 64] &= !(1u64 << (i % 64));
    }

    pub fn clear_all(&mut self) {
        self.qwords.iter_mut().for_each(|q| *q = 0);
    }
}
