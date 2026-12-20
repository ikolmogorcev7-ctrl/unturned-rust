//! Shader modules and the driver's pipeline cache live for one logical device.
//! Only the render thread creates graphics pipelines. No data crosses devices.
use super::Result;
use ash::vk;
use std::{cell::RefCell, io::Cursor};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Program {
    Scene,
    Bodies,
    Ground,
    Outline,
    Overlay,
    Menu,
    Grayscale,
    Halo,
    Lambert,
    Material,
    #[cfg(test)]
    Probe(u32),
}

type Pair = (vk::ShaderModule, vk::ShaderModule);

impl Program {
    fn words(self) -> Result<(Vec<u32>, Vec<u32>)> {
        macro_rules! code {
            ($prefix:literal) => {
                (
                    include_bytes!(concat!(env!("OUT_DIR"), "/", $prefix, "vs_main.spv")),
                    include_bytes!(concat!(env!("OUT_DIR"), "/", $prefix, "fs_main.spv")),
                )
            };
        }
        let (vertex, fragment): (&[u8], &[u8]) = match self {
            Self::Scene => code!(""),
            Self::Bodies => (
                include_bytes!(concat!(env!("OUT_DIR"), "/vs_body.spv")),
                code!("").1,
            ),
            Self::Ground => code!("ground_"),
            Self::Outline => code!("outline_"),
            Self::Overlay => code!("overlay_"),
            Self::Menu => code!("blur_"),
            Self::Grayscale => code!("grayscale_"),
            Self::Halo => code!("halo_"),
            Self::Lambert => code!("lambert_"),
            Self::Material => code!("material_"),
            #[cfg(test)]
            Self::Probe(bits) => {
                return Ok((
                    ash::util::read_spv(&mut Cursor::new(code!("").0.as_slice()))?,
                    super::texture_probe::fragment_spirv(f32::from_bits(bits)),
                ));
            }
        };
        Ok((
            ash::util::read_spv(&mut Cursor::new(vertex))?,
            ash::util::read_spv(&mut Cursor::new(fragment))?,
        ))
    }
}

pub(super) struct Programs {
    pub driver: vk::PipelineCache,
    modules: RefCell<Vec<(Program, Pair)>>,
}

impl Programs {
    pub fn new(device: &ash::Device) -> std::result::Result<Self, vk::Result> {
        // SAFETY: this live device starts with an empty cache. No untrusted
        // initial driver data is accepted from disk.
        let driver =
            unsafe { device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)? };
        Ok(Self {
            driver,
            modules: RefCell::new(Vec::new()),
        })
    }

    pub fn pair(&self, device: &ash::Device, key: Program) -> Result<Pair> {
        let mut entries = self.modules.try_borrow_mut()?;
        if let Some((_, pair)) = entries.iter().find(|(k, _)| *k == key) {
            return Ok(*pair);
        }
        entries.try_reserve(1)?;
        let (vs, fs) = key.words()?;
        // SAFETY: the only sources are fixed build-time Naga outputs and the
        // test-only sample-LOD probe. The aligned words live through creation.
        // Entries are private to the creating DeviceContext and are never evicted.
        let pair = unsafe {
            let vertex = device
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&vs), None)?;
            match device
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&fs), None)
            {
                Ok(fragment) => (vertex, fragment),
                Err(err) => {
                    device.destroy_shader_module(vertex, None);
                    return Err(err.into());
                }
            }
        };
        entries.push((key, pair));
        Ok(pair)
    }

    /// The caller owns the creating device and has joined all pipeline builds.
    pub unsafe fn destroy(&mut self, device: &ash::Device) {
        // SAFETY: called once by the device owner, prior to vkDestroyDevice.
        unsafe {
            for (_, (vs, fs)) in self.modules.get_mut().drain(..) {
                device.destroy_shader_module(fs, None);
                device.destroy_shader_module(vs, None);
            }
            device.destroy_pipeline_cache(self.driver, None);
        }
    }
}

#[cfg(test)]
pub(super) fn exercise_cache(device: &ash::Device) -> Result<()> {
    let mut programs = Programs::new(device)?;
    let result = (|| -> Result<()> {
        let keys = [
            Program::Scene,
            Program::Bodies,
            Program::Ground,
            Program::Outline,
            Program::Overlay,
            Program::Menu,
            Program::Grayscale,
            Program::Halo,
            Program::Lambert,
            Program::Material,
        ];
        // The uncached control recreates and frees the same modules after
        // every pass without creating pipelines or altering driver state.
        let mut times = Vec::new();
        for cached in [false, true] {
            let start = std::time::Instant::now();
            let mut builds = 0;
            for _ in 0..100 {
                for key in keys {
                    let before = programs.modules.borrow().len();
                    programs.pair(device, key)?;
                    builds += programs.modules.borrow().len() - before;
                }
                if !cached {
                    // SAFETY: this test is the sole owner, no module escaped
                    // and no pipeline build or GPU operation is in flight.
                    for (_, (vs, fs)) in programs.modules.get_mut().drain(..) {
                        // SAFETY: These test modules belong to this device and were never
                        // submitted. This iteration uniquely owns the pair.
                        unsafe {
                            device.destroy_shader_module(fs, None);
                            device.destroy_shader_module(vs, None);
                        }
                    }
                }
            }
            times.push(start.elapsed());
            if builds != keys.len() * if cached { 1 } else { 100 } {
                return Err("unexpected shader module creation count".into());
            }
        }
        let retained = programs.modules.borrow().clone();
        for (key, pair) in retained {
            if programs.pair(device, key)? != pair {
                return Err("shader handle changed during reuse".into());
            }
        }
        eprintln!(
            "shader reuse: 100 passes, {} vs {} modules, timings {times:?}",
            keys.len() * 200,
            keys.len() * 2
        );
        Ok(())
    })();
    // SAFETY: no graphics pipeline was submitted and all lookups returned.
    unsafe { programs.destroy(device) };
    result
}
