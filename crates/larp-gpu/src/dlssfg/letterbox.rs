//! A cutscene's black bars in the title's picture, for DLSS-G.
//!
//! The title draws its cinematic bars over a picture of the whole frame,
//! and its motion vectors still move the scene behind them. DLSS-G then
//! moves black bar pixels into the picture and the picture into the bars,
//! and every edge of the bars smears in the generated frames. Three
//! columns of the HUD-less picture are read back each frame; where they
//! show the same bars two readings running, the motion vectors under the
//! bars are cleared, so the bars stand still as they do on screen.
//!
//! `LARP_FG_LETTERBOX=0` turns it off.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_BOX, D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_READBACK, D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    D3D12_RANGE, D3D12_RESOURCE_DESC, D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_STATE_COPY_DEST,
    D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_SUBRESOURCE_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION,
    D3D12_TEXTURE_COPY_LOCATION_0, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
    D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ID3D12GraphicsCommandList, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_TYPELESS, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
    DXGI_FORMAT_B8G8R8X8_UNORM, DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_FORMAT_R10G10B10A2_TYPELESS, DXGI_FORMAT_R10G10B10A2_UNORM,
    DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16G16B16A16_TYPELESS, DXGI_SAMPLE_DESC,
};

use crate::host::transition;

/// `LARP_FG_LETTERBOX=0`: the bars are not looked for, and the motion
/// vectors behind them are given to DLSS-G as the title made them.
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::enabled_by_default("LARP_FG_LETTERBOX");
        if !on {
            tracing::info!("DLSS frame generation: cutscene bars are not looked for (LARP_FG_LETTERBOX=0)");
        }
        on
    })
}

/// Bars are on screen now (as of the last reading): a cutscene.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Whether a cutscene's bars are on screen.
pub(super) fn shown() -> bool {
    SHOWN.load(Relaxed)
}

/// No bars are known any longer, as when frame generation stops.
pub(super) fn hide() {
    SHOWN.store(false, Relaxed);
}

/// The columns read, as shares of the picture's width.
const COLUMNS: [u32; 3] = [1, 2, 3];
const COLUMN_SHARES: u32 = 4;
/// Readings in flight at most.
const PROBES: usize = 3;
/// `D3D12_TEXTURE_DATA_PITCH_ALIGNMENT` and the placement alignment.
const ROW_PITCH: u64 = 256;
const PLACEMENT: u64 = 512;

/// The rows of black at the top and the bottom of a picture `height` tall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Bars {
    pub top: u32,
    pub bottom: u32,
    pub height: u32,
}

impl Bars {
    /// The rows of a texture `rows` tall (stretched over the same picture)
    /// wholly under each bar.
    fn scaled(&self, rows: u32) -> [u32; 2] {
        let h = u64::from(self.height.max(1));
        [self.top, self.bottom].map(|bar| (u64::from(bar) * u64::from(rows) / h) as u32)
    }
}

/// Bars in columns of a picture: each column says, row by row, whether
/// that row is black there. Both bars must be in every column, between
/// 2% and 25% of the height each and within 1% of each other, as a
/// cutscene's are; a black frame or a dark sky is not bars.
pub(super) fn bars_in(columns: &[Vec<bool>]) -> Option<(u32, u32)> {
    let height = columns.first()?.len();
    if height < 64 || columns.iter().any(|c| c.len() != height) {
        return None;
    }
    let run = |rows: &mut dyn Iterator<Item = &bool>| rows.take_while(|&&black| black).count();
    let top = columns.iter().map(|c| run(&mut c.iter())).min()?;
    let bottom = columns.iter().map(|c| run(&mut c.iter().rev())).min()?;
    let (least, most, apart) = ((height / 50).max(2), height / 4, (height / 100).max(2));
    let fits = |bar: usize| (least..=most).contains(&bar);
    (fits(top) && fits(bottom) && top.abs_diff(bottom) <= apart).then_some((top as u32, bottom as u32))
}

/// How a pixel of `format` is read: its size, and whether it is black.
fn pixel(format: DXGI_FORMAT) -> Option<(usize, fn(&[u8]) -> bool)> {
    fn eight(p: &[u8]) -> bool {
        p[0] <= 3 && p[1] <= 3 && p[2] <= 3
    }
    fn ten(p: &[u8]) -> bool {
        let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
        (0..3).all(|i| (v >> (10 * i)) & 0x3ff <= 12)
    }
    fn half(p: &[u8]) -> bool {
        // Below 2^-8 either way.
        (0..3).all(|i| u16::from_le_bytes([p[2 * i], p[2 * i + 1]]) & 0x7fff <= 0x1c00)
    }
    match format {
        DXGI_FORMAT_R8G8B8A8_TYPELESS
        | DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        | DXGI_FORMAT_B8G8R8A8_TYPELESS
        | DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        | DXGI_FORMAT_B8G8R8X8_UNORM => Some((4, eight)),
        DXGI_FORMAT_R10G10B10A2_TYPELESS | DXGI_FORMAT_R10G10B10A2_UNORM => Some((4, ten)),
        DXGI_FORMAT_R16G16B16A16_TYPELESS | DXGI_FORMAT_R16G16B16A16_FLOAT => Some((8, half)),
        _ => None,
    }
}

/// One reading: the columns of one frame's picture, copied back.
struct Probe {
    buffer: ID3D12Resource,
    format: DXGI_FORMAT,
    height: u32,
    /// Our fence's value behind the list that copies into it; 0 while it
    /// is free.
    sent: u64,
}

impl Probe {
    fn stride(height: u32) -> u64 {
        (u64::from(height) * ROW_PITCH).next_multiple_of(PLACEMENT)
    }
}

/// The bars as last read, and what reads and clears them.
#[derive(Default)]
pub(super) struct Letterbox {
    probes: Vec<Probe>,
    /// The probe recorded on the list being recorded, if one was.
    recorded: Option<usize>,
    /// The last reading and how many readings running it has held.
    last: Option<(u32, u32)>,
    held: u32,
    /// The bars cleared under, once they have held.
    bars: Option<Bars>,
    /// Zeros of the motion vectors' format, as wide as they are and a
    /// quarter of their height.
    zeros: Option<(ID3D12Resource, [u32; 2], i32)>,
}

impl Letterbox {
    /// Takes in the readings whose copies have finished, `finished` being
    /// our fence's completed value.
    pub(super) fn read(&mut self, finished: u64) {
        let mut done: Vec<usize> = (0..self.probes.len())
            .filter(|&i| self.probes[i].sent != 0 && self.probes[i].sent <= finished)
            .collect();
        done.sort_by_key(|&i| self.probes[i].sent);
        for i in done {
            let found = read_probe(&self.probes[i]);
            self.probes[i].sent = 0;
            self.take(found.map(|(top, bottom)| Bars { top, bottom, height: self.probes[i].height }));
        }
    }

    fn take(&mut self, found: Option<Bars>) {
        let key = found.map(|b| (b.top, b.bottom));
        let near = |a: (u32, u32), b: (u32, u32)| a.0.abs_diff(b.0) <= 1 && a.1.abs_diff(b.1) <= 1;
        self.held = match (self.last, key) {
            (Some(a), Some(b)) if near(a, b) => self.held + 1,
            _ => 1,
        };
        self.last = key;
        // Bars are cleared under only once two readings agree, and no
        // longer from the first reading without them.
        let bars = found.filter(|_| self.held >= 2);
        if bars != self.bars {
            match bars {
                Some(b) => tracing::info!(top = b.top, bottom = b.bottom, height = b.height, "DLSS frame generation: cutscene bars on screen"),
                None => tracing::info!("DLSS frame generation: cutscene bars gone"),
            }
        }
        self.bars = bars;
        SHOWN.store(bars.is_some(), Relaxed);
    }

    /// Records on `list` the clearing of the motion vectors (`vectors`, of
    /// which the frame uses `used`, in `rest` between uses) under the bars
    /// last read, then the copy of three columns of `picture` (`size`,
    /// readable as a copy's source) for the next reading.
    ///
    /// # Safety
    /// An open list of ours; live textures in the states named.
    pub(super) unsafe fn record(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        vectors: &ID3D12Resource,
        used: [u32; 2],
        rest: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATES,
        picture: &ID3D12Resource,
        size: [u32; 2],
    ) {
        self.recorded = None;
        if let Some(bars) = self.bars.filter(|b| b.height == size[1]) {
            // SAFETY: as the caller's.
            unsafe { self.clear(list, vectors, used, rest, bars) };
        }
        // SAFETY: as the caller's.
        unsafe { self.probe(list, picture, size) };
    }

    unsafe fn clear(
        &mut self,
        list: &ID3D12GraphicsCommandList,
        vectors: &ID3D12Resource,
        used: [u32; 2],
        rest: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATES,
        bars: Bars,
    ) {
        let [top, bottom] = bars.scaled(used[1]);
        let rows = used[1] / 4 + 1;
        if used[0] == 0 || (top == 0 && bottom == 0) || top.max(bottom) > rows {
            return;
        }
        // SAFETY: a live texture.
        let desc = unsafe { vectors.GetDesc() };
        let key = ([used[0], rows], desc.Format.0);
        if self.zeros.as_ref().is_none_or(|(_, size, format)| (*size, *format) != key) {
            let zeros = D3D12_RESOURCE_DESC {
                Width: u64::from(used[0]),
                Height: rows,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Alignment: 0,
                Flags: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAG_NONE,
                ..desc
            };
            // A committed texture starts zeroed.
            self.zeros = super::texture(&zeros, D3D12_RESOURCE_STATE_COPY_SOURCE).map(|t| (t, key.0, key.1));
        }
        let Some((zeros, _, _)) = self.zeros.as_ref() else { return };
        // SAFETY: as the caller's; the zeros are ours, in a copy's source state.
        unsafe {
            list.ResourceBarrier(&[transition(vectors, rest, D3D12_RESOURCE_STATE_COPY_DEST)]);
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(vectors),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(zeros),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            for (y, rows) in [(0, top), (used[1] - bottom, bottom)] {
                if rows != 0 {
                    let band = D3D12_BOX { left: 0, top: 0, front: 0, right: used[0], bottom: rows, back: 1 };
                    list.CopyTextureRegion(&to, 0, y, 0, &from, Some(&band));
                }
            }
            list.ResourceBarrier(&[transition(vectors, D3D12_RESOURCE_STATE_COPY_DEST, rest)]);
        }
    }

    unsafe fn probe(&mut self, list: &ID3D12GraphicsCommandList, picture: &ID3D12Resource, size: [u32; 2]) {
        // SAFETY: a live texture.
        let format = unsafe { picture.GetDesc() }.Format;
        if pixel(format).is_none() || size[0] < COLUMN_SHARES || size[1] < 64 {
            static SAID: AtomicBool = AtomicBool::new(false);
            if !SAID.swap(true, Relaxed) {
                tracing::info!(format = format.0, ?size, "DLSS frame generation: cutscene bars not looked for in this picture (said once)");
            }
            return;
        }
        self.probes.retain(|p| p.sent != 0 || (p.height == size[1] && p.format == format));
        let index = match self.probes.iter().position(|p| p.sent == 0) {
            Some(i) => i,
            None if self.probes.len() < PROBES => {
                let Some(buffer) = readback(Probe::stride(size[1]) * COLUMNS.len() as u64) else { return };
                self.probes.push(Probe { buffer, format, height: size[1], sent: 0 });
                self.probes.len() - 1
            }
            None => return,
        };
        let probe = &self.probes[index];
        // SAFETY: as the caller's; the buffer is ours and free.
        unsafe {
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(picture),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            for (i, share) in COLUMNS.into_iter().enumerate() {
                let x = size[0] * share / COLUMN_SHARES;
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&probe.buffer),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: Probe::stride(size[1]) * i as u64,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                Format: format,
                                Width: 1,
                                Height: size[1],
                                Depth: 1,
                                RowPitch: ROW_PITCH as u32,
                            },
                        },
                    },
                };
                let column = D3D12_BOX { left: x, top: 0, front: 0, right: x + 1, bottom: size[1], back: 1 };
                list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&column));
            }
        }
        self.recorded = Some(index);
    }

    /// The list recorded last ran, and our fence will pass `sent` behind
    /// it; `ran` false: it did not, and the copy it held is not waited for.
    pub(super) fn sent(&mut self, ran: bool, sent: u64) {
        if let Some(i) = self.recorded.take()
            && ran
        {
            self.probes[i].sent = sent.max(1);
        }
    }
}

fn readback(bytes: u64) -> Option<ID3D12Resource> {
    let host = crate::host::host()?;
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a buffer.
    unsafe { host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut made) }
        .ok()?;
    made.inspect(|b| crate::hostmem::committed(crate::hostmem::Pool::FrameGen, &heap, b))
}

/// The bars in a finished probe.
fn read_probe(probe: &Probe) -> Option<(u32, u32)> {
    let (size, black) = pixel(probe.format)?;
    let stride = Probe::stride(probe.height) as usize;
    let len = stride * COLUMNS.len();
    let mut data = std::ptr::null_mut();
    // SAFETY: a readback buffer of ours whose copy has finished, `len` long.
    unsafe {
        probe.buffer.Map(0, Some(&D3D12_RANGE { Begin: 0, End: len }), Some(&mut data)).ok()?;
        if data.is_null() {
            probe.buffer.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            return None;
        }
        let bytes = std::slice::from_raw_parts(data.cast::<u8>(), len);
        let columns: Vec<Vec<bool>> = (0..COLUMNS.len())
            .map(|c| {
                (0..probe.height as usize)
                    .map(|row| {
                        let at = c * stride + row * ROW_PITCH as usize;
                        black(&bytes[at..at + size])
                    })
                    .collect()
            })
            .collect();
        probe.buffer.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        bars_in(&columns)
    }
}

#[cfg(test)]
mod tests {
    use super::{Bars, Letterbox, bars_in};

    fn column(height: usize, top: usize, bottom: usize) -> Vec<bool> {
        (0..height).map(|r| r < top || r >= height - bottom).collect()
    }

    #[test]
    fn cutscene_bars_are_found_and_nothing_else() {
        let h = 1080;
        // 2.39:1 in 16:9: 138 rows each.
        let bars = vec![column(h, 138, 138), column(h, 138, 138), column(h, 140, 138)];
        assert_eq!(bars_in(&bars), Some((138, 138)));
        // No bars; a black frame; a dark sky at the top only.
        assert_eq!(bars_in(&vec![column(h, 0, 0); 3]), None);
        assert_eq!(bars_in(&vec![vec![true; h]; 3]), None);
        assert_eq!(bars_in(&vec![column(h, 300, 0); 3]), None);
        // Uneven, or too thin to be bars.
        assert_eq!(bars_in(&vec![column(h, 138, 60); 3]), None);
        assert_eq!(bars_in(&vec![column(h, 10, 10); 3]), None);
        // Bars in two columns, something dark at the top of the third.
        assert_eq!(bars_in(&[column(h, 138, 138), column(h, 138, 138), column(h, 0, 138)]), None);
    }

    #[test]
    fn bars_are_cleared_under_once_two_readings_agree() {
        let mut lb = Letterbox::default();
        let b = Bars { top: 138, bottom: 138, height: 1080 };
        lb.take(Some(b));
        assert_eq!(lb.bars, None);
        lb.take(Some(Bars { top: 139, ..b }));
        assert_eq!(lb.bars, Some(Bars { top: 139, ..b }));
        lb.take(None);
        assert_eq!(lb.bars, None);
        // Scaled to vectors at two thirds of the height: whole rows only.
        assert_eq!(b.scaled(720), [92, 92]);
        assert_eq!(Bars { top: 139, bottom: 1, height: 1080 }.scaled(720), [92, 0]);
    }
}
