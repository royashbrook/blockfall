// Links one mesher and nothing else. With no MESH defined it is the empty baseline.
#include <stddef.h>
#include <stdint.h>

#ifdef MESH
extern uint32_t MESH(const void *, const uint16_t *, size_t, uint32_t *, size_t, uint32_t *, size_t, uint32_t *, size_t);
#endif
static uint32_t input[36448 / 4], vtx[1 << 16], idx[1 << 16], out[3];

int main(void) {
    static const uint16_t doors[1];
#ifdef MESH
    MESH(input, doors, 0, vtx, 1 << 16, idx, 1 << 16, out, 3);
#endif
    return (int)(out[0] + input[0] + vtx[0] + idx[0] + doors[0]);
}
