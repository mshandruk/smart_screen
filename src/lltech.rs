use anyhow::{Context, Result};
use chrono::{Datelike, Timelike};
use hidapi::{HidApi, HidDevice};
use sysinfo;

pub trait DisplayTransport {
    fn send_packet(&self, packet: &[u8]) -> Result<()>;
}

pub struct HidTransport {
    pub dev: HidDevice,
}

pub struct MetricsReport {
    pub cpu_temp: u8,
    pub cpu_load_percent: u8,
    pub cpu_speed_mhz: u16,
    pub gpu_temp: u8,
    pub gpu_load: u16,
    pub gpu_ram_used: u64,
    pub ram_used_bytes: u64,
    pub ram_load_percent: u8,
}

pub struct SystemReport {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub brightness: u8,
}

pub fn discover_hid_device(vid: u16, pid: u16) -> Result<HidDevice, anyhow::Error> {
    let api = HidApi::new()?;
    let dev = api
        .device_list()
        .find(|d| d.vendor_id() == vid && d.product_id() == pid)
        .context("llTech display not found")?
        .open_device(&api)?;
    Ok(dev)
}

pub const PACKET_SIZE: usize = 64;

pub struct LLTechPacketBuilder;

impl LLTechPacketBuilder {
    // --- Пакет 0x03: Дата, Время и Яркость ---
    fn build_system_packet(&self, system_report: &SystemReport) -> [u8; PACKET_SIZE] {
        let mut packet = [0u8; PACKET_SIZE];
        packet[0] = 0x03;
        packet[1] = 0x01;

        // По дампу: 0x15 0x1a -> 21 и 26 (21 век, 26 год)
        packet[2] = (system_report.year / 100 + 1) as u8;
        packet[3] = (system_report.year % 100) as u8;
        packet[4] = system_report.month;
        packet[5] = system_report.day;
        packet[6] = system_report.hour;
        packet[7] = system_report.minute;
        packet[8] = system_report.second;
        packet[9] = 0x06; // Статический флаг (без него мигает дисплей)
        packet[10] = system_report.brightness; // Яркость 0-100

        packet
    }

    // --- Пакет 0x02: Слоты датчиков ---
    fn build_metric_packets(&self, metrics_report: &MetricsReport) -> [[u8; PACKET_SIZE]; 2] {
        // The packet format:
        // The first two bytes are service bytes.
        // The three bytes per sensor: first byte: label widget slot, next two bytes: a sensor value

        let mut packet1: [u8; PACKET_SIZE] = [
            0x02, 0x14, 0x01, 0x00, 0x00, // [3..4]   CPU Temp
            0x02, 0x00, 0x00, // [6..7]   CPU Clock
            0x03, 0x00, 0x00, // [9..10]  CPU Load %
            0x04, 0x00, 0x00, 0x05, 0x00, 0x00, // [15..16] GPU Temp
            0x06, 0x00, 0x00, // [18..19] GPU Clock MHz
            0x07, 0x00, 0x00, // [21..22] GPU Load %
            0x08, 0x00, 0x00, 0x09, 0x00, 0x00, // [27..28] GPU VRAM MB
            0x0a, 0x00, 0x00, // [30..31] RAM Used MB
            0x0b, 0x00, 0x00, // [33..34] RAM Total MB
            0x0c, 0x00, 0x00, // [36..37] RAM Load %
            0x0d, 0x00, 0x00, // Storage
            0x0e, 0x00, 0x00, // Storage
            0x0f, 0x00, 0x00, 0x10, 0x00, 0x00, // Net
            0x11, 0x00, 0x00, // Net
            0x12, 0x00, 0x00, 0x13, 0x00, 0x00, 0x14, 0x00, 0x00, 0x00, 0x00,
        ];

        let gpu_ram_used_mb = Self::bytes_to_megabytes(metrics_report.gpu_ram_used);
        let ram_used_mb = Self::bytes_to_megabytes(metrics_report.ram_used_bytes);

        Self::write_u16_be(&mut packet1, 3, metrics_report.cpu_temp as u16);
        Self::write_u16_be(&mut packet1, 6, metrics_report.cpu_speed_mhz);
        Self::write_u16_be(&mut packet1, 9, metrics_report.cpu_load_percent as u16);
        Self::write_u16_be(&mut packet1, 15, metrics_report.gpu_temp as u16);
        Self::write_u16_be(&mut packet1, 21, metrics_report.gpu_load);
        Self::write_u16_be(&mut packet1, 27, gpu_ram_used_mb);
        Self::write_u16_be(&mut packet1, 30, ram_used_mb);
        Self::write_u16_be(&mut packet1, 36, metrics_report.ram_load_percent as u16);

        let mut packet2 = [0u8; PACKET_SIZE];
        let mut packet2_head: [u8; 48] = [
            0x00, 0x0d, 0x02, 0x00, 0x00, // [3..4]   RAM Used MB
            0x05, 0x00, 0x00, // [6..7]   RAM Load %
            0x07, 0x00, 0x00, // [9..10]  RAM Load %
            0x09, 0x00, 0x00, // [12..13] RAM Load %
            0x0a, 0x00, 0x00, // [15..16] CPU Temp
            0x0b, 0x00, 0x00, // [18..19] GPU Temp
            0x0c, 0x00, 0x00, // [21..22] GPU Load %
            0x0d, 0x00, 0x00, // [24..25] CPU Clock
            0x0f, 0x00, 0x00, // [27..28] RAM Load %
            0x13, 0x00, 0x00, 0x14, 0x00, 0x00, 0x17, 0x00, 0x00, 0x19, 0x00, 0x30, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00,
        ];

        Self::write_u16_be(&mut packet2_head, 3, ram_used_mb);
        Self::write_u16_be(&mut packet2_head, 6, metrics_report.ram_load_percent as u16);
        Self::write_u16_be(&mut packet2_head, 15, metrics_report.cpu_temp as u16);
        Self::write_u16_be(&mut packet2_head, 18, metrics_report.gpu_temp as u16);
        Self::write_u16_be(&mut packet2_head, 21, metrics_report.gpu_load);
        Self::write_u16_be(&mut packet2_head, 24, metrics_report.cpu_speed_mhz);
        packet2[..48].copy_from_slice(&packet2_head);

        [packet1, packet2]
    }

    #[inline]
    fn write_u16_be(buffer: &mut [u8], offset: usize, value: u16) {
        buffer[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
    }

    fn bytes_to_megabytes(value_bytes: u64) -> u16 {
        u16::try_from(value_bytes / 1024 / 1024).unwrap_or(u16::MAX)
    }
}


impl DisplayTransport for HidTransport {
    fn send_packet(&self, packet: &[u8]) -> Result<()> {
        let mut buf = vec![0x00];
        buf.extend_from_slice(packet);
        self.dev.write(&buf).context("HID write failed")?;
        Ok(())
    }
}

pub struct CpuMetrics {
    pub temperature: u8,
    pub load_percent: u8,
    pub speed_mhz: u16,
}
pub trait CpuMetricsProvider {
    fn read(&mut self) -> CpuMetrics;
}

#[cfg(target_os = "linux")]
#[cfg(target_os = "linux")]
pub struct LinuxCpuMetricsProvider {
    sys: sysinfo::System,
    components: sysinfo::Components,
}

#[cfg(target_os = "linux")]
impl LinuxCpuMetricsProvider {
    pub fn new() -> Self {
        Self {
            sys: sysinfo::System::new_with_specifics(
                sysinfo::RefreshKind::default().with_cpu(sysinfo::CpuRefreshKind::everything()),
            ),
            components: sysinfo::Components::new_with_refreshed_list(),
        }
    }
}
#[cfg(target_os = "linux")]
impl CpuMetricsProvider for LinuxCpuMetricsProvider {
    fn read(&mut self) -> CpuMetrics {
        self.sys.refresh_cpu_all();
        self.components.refresh(true);
        let temperature = self
            .components
            .iter()
            .find(|c| {
                let l = c.label().to_uppercase();
                l.contains("CPU")
                    || l.contains("CORE")
                    || l.contains("PACKAGE")
                    || l.contains("TCTL")
            })
            .and_then(|c| c.temperature())
            .unwrap_or(0.0)
            .round()
            .clamp(0.0, 255.0) as u8;

        let load_percent = self.sys.global_cpu_usage().round().clamp(0.0, 100.0) as u8;
        let speed_mhz = self
            .sys
            .cpus()
            .first()
            .map(|c| c.frequency() as u16)
            .unwrap_or(0);

        CpuMetrics {
            temperature,
            load_percent,
            speed_mhz,
        }
    }
}

pub struct MemoryMetrics {
    used_bytes: u64,
    load_percent: u8,
}
pub trait MemoryMetricsProvider {
    fn read(&mut self) -> MemoryMetrics;
}

pub struct SysInfoMemoryMetricsProvider {
    sys: sysinfo::System,
}

impl SysInfoMemoryMetricsProvider {
    pub fn new() -> Self {
        Self {
            sys: sysinfo::System::new_with_specifics(
                sysinfo::RefreshKind::default()
                    .with_memory(sysinfo::MemoryRefreshKind::everything()),
            ),
        }
    }
}
pub fn usage_percent(used: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }

    let percent = (used as f64 / total as f64) * 100.0;
    percent.round().clamp(0.0, 100.0) as u8
}
impl MemoryMetricsProvider for SysInfoMemoryMetricsProvider {
    fn read(&mut self) -> MemoryMetrics {
        self.sys.refresh_memory();
        let used_bytes = self.sys.used_memory();
        MemoryMetrics {
            used_bytes,
            load_percent: usage_percent(used_bytes, self.sys.total_memory()),
        }
    }
}

#[cfg(target_os = "windows")]
use crate::Monitor;

#[cfg(target_os = "windows")]
pub struct WindowsCpuMetricsProvider {
    monitor: Monitor,
}

#[cfg(target_os = "windows")]
use crate::libhwmon::HttpDatasource;
#[cfg(target_os = "windows")]
impl WindowsCpuMetricsProvider {
    pub fn new() -> Self {
        Self {
            monitor: Monitor::new(Box::new(HttpDatasource::new(
                "http://localhost:8085/data.json",
            ))),
        }
    }
}

#[cfg(target_os = "windows")]
impl CpuMetricsProvider for WindowsCpuMetricsProvider {
    fn read(&mut self) -> CpuMetrics {
        let temperature = self
            .monitor
            .get_cpu_temp()
            .map(|t| t.round() as u8)
            .unwrap_or(0);
        CpuMetrics {
            temperature,
            load_percent: 50,
            speed_mhz: 50,
        }
    }
}

pub fn default_cpu_metrics_provider() -> Box<dyn CpuMetricsProvider> {
    #[cfg(target_os = "linux")]
    {
        Box::new(LinuxCpuMetricsProvider::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(WindowsCpuMetricsProvider::new())
    }
}

pub struct MetricCollector {
    memory_metrics_provider: Box<dyn MemoryMetricsProvider>,
    cpu_metrics_provider: Box<dyn CpuMetricsProvider>,
}

impl MetricCollector {
    pub fn new(cpu_metrics_provider: Box<dyn CpuMetricsProvider>) -> Self {
        Self {
            cpu_metrics_provider,
            memory_metrics_provider: Box::new(SysInfoMemoryMetricsProvider::new()),
        }
    }

    pub fn collect(&mut self) -> MetricsReport {
        let cpu_metrics = self.cpu_metrics_provider.read();
        let memory_metrics = self.memory_metrics_provider.read();
        let (gpu_temp, gpu_load, gpu_ram_used) = crate::gpu::read_gpu_metric();
        MetricsReport {
            cpu_temp: cpu_metrics.temperature,
            cpu_load_percent: cpu_metrics.load_percent,
            cpu_speed_mhz: cpu_metrics.speed_mhz,
            gpu_temp,
            gpu_load: gpu_load as u16,
            gpu_ram_used,
            ram_load_percent: memory_metrics.load_percent,
            ram_used_bytes: memory_metrics.used_bytes,
        }
    }
}

pub struct SmartMonitor<'a> {
    metric_collector: &'a mut MetricCollector,
    packet_builder: &'a LLTechPacketBuilder,
    display_transport: Box<dyn DisplayTransport>,
}

impl<'a> SmartMonitor<'a> {
    pub fn new(
        metric_collector: &'a mut MetricCollector,
        packet_builder: &'a LLTechPacketBuilder,
        display_transport: Box<dyn DisplayTransport>,
    ) -> Self {
        Self {
            metric_collector,
            packet_builder,
            display_transport,
        }
    }

    pub fn tick(&mut self) -> Result<()> {
        // Статус 0x03 (Яркость/Дата)
        let now = chrono::Local::now();
        let system_report = SystemReport {
            year: now.year() as u16,
            month: now.month() as u8,
            day: now.day() as u8,
            hour: now.hour() as u8,
            minute: now.minute() as u8,
            second: now.second() as u8,
            brightness: 100,
        };
        let system_packet = self.packet_builder.build_system_packet(&system_report);
        self.display_transport.send_packet(&system_packet)?;

        let metrics = self.metric_collector.collect();
        let metric_packets = self.packet_builder.build_metric_packets(&metrics);

        for metric_packet in metric_packets {
            self.display_transport.send_packet(&metric_packet)?;
        }

        Ok(())
    }
}
