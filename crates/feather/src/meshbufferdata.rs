pub(crate) struct MeshBufferData {
    pub buffer_handle: usize,
    pub vertex_begin_index: usize,
    pub index_begin_index: usize,
    pub index_size: usize,
}

impl MeshBufferData {
    pub fn new(
        buffer_handle: usize,
        vertex_begin_index: usize,
        index_begin_index: usize,
        index_size: usize,
    ) -> Self {
        Self {
            buffer_handle,
            vertex_begin_index,
            index_begin_index,
            index_size,
        }
    }
}
