use libc::c_int;

use crate::error::{Error, Result};

pub const BLOCKS_MAPPED_FROM: usize = 128 << 10;

const TAKEN: c_int = 1;

pub fn map_large_blocks_alone() -> Result<()> {
    let threshold = c_int::try_from(BLOCKS_MAPPED_FROM).map_err(|_| Error::BlocksNotMapped {
        from: BLOCKS_MAPPED_FROM,
    })?;

    let answered = unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, threshold) };

    if answered == TAKEN {
        Ok(())
    } else {
        Err(Error::BlocksNotMapped {
            from: BLOCKS_MAPPED_FROM,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;

    use super::{BLOCKS_MAPPED_FROM, map_large_blocks_alone};

    const A_BLOCK_THAT_WOULD_RAISE_THE_THRESHOLD: usize = 8 << 20;

    fn bytes_mapped_alone() -> usize {
        unsafe { libc::mallinfo2() }.hblkhd
    }

    #[test]
    fn a_large_block_is_mapped_alone_and_handed_back_whatever_was_freed_before_it() {
        map_large_blocks_alone().expect("the allocator takes the threshold");

        drop(black_box(vec![
            1_u8;
            A_BLOCK_THAT_WOULD_RAISE_THE_THRESHOLD
        ]));

        let before = bytes_mapped_alone();
        let block = black_box(vec![1_u8; 2 * BLOCKS_MAPPED_FROM]);
        let while_held = bytes_mapped_alone();

        drop(block);

        let once_freed = bytes_mapped_alone();

        assert!(while_held >= before + 2 * BLOCKS_MAPPED_FROM);
        assert!(once_freed < while_held);
    }
}
