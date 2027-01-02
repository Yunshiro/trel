//! Native ERP Lite example built on the Trel deterministic runtime and wgpu renderer.
//!
//! The app implements [`trel::runtime::App`] directly (no generated code): state
//! is plain serializable data, semantic actions and intents mutate it through a
//! `Session`, and the same committed semantic tree drives the native window
//! through `run_dynamic` and offscreen PNG snapshots.

mod view;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use trel::prelude::*;
use trel::theme::Theme;

use trel_render_wgpu::automation::run_demo_script as record_demo_script;
use trel_render_wgpu::{
    run_controller, ColorScheme, ControlServerConfig, DemoRecordOptions, DemoScript,
    NativeRenderer, PaintError, PlatformError, RecordOutput, RenderOptions, RgbaImage, SessionHost,
    Size,
};

/// Logical window size used for the native window and offscreen snapshots.
pub const WINDOW_SIZE: Size = Size {
    width: 1440.0,
    height: 920.0,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Overview,
    Purchasing,
    Inventory,
    Invoices,
    Suppliers,
    Activity,
    Settings,
}

impl Section {
    pub const ALL: [Section; 7] = [
        Section::Overview,
        Section::Purchasing,
        Section::Inventory,
        Section::Invoices,
        Section::Suppliers,
        Section::Activity,
        Section::Settings,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Section::Overview => "overview",
            Section::Purchasing => "purchasing",
            Section::Inventory => "inventory",
            Section::Invoices => "invoices",
            Section::Suppliers => "suppliers",
            Section::Activity => "activity",
            Section::Settings => "settings",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Section::Overview => "Overview",
            Section::Purchasing => "Purchasing",
            Section::Inventory => "Inventory",
            Section::Invoices => "Invoices",
            Section::Suppliers => "Suppliers",
            Section::Activity => "Activity",
            Section::Settings => "Settings",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Section::Overview => {
                "Monitor inventory, approvals and cash flow across Atlas Manufacturing."
            }
            Section::Purchasing => {
                "Review purchase orders, approve spend and receive incoming stock."
            }
            Section::Inventory => "Track stock levels by warehouse and replenish low-stock items.",
            Section::Invoices => "Monitor receivables and mark customer invoices as paid.",
            Section::Suppliers => "Approved suppliers, contacts, terms and delivery performance.",
            Section::Activity => "Audit trail of approvals, receipts, stock moves and payments.",
            Section::Settings => "Approval thresholds and procurement automation preferences.",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.key() == raw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupplierStatus {
    Active,
    OnHold,
}

impl SupplierStatus {
    pub const fn label(self) -> &'static str {
        match self {
            SupplierStatus::Active => "Active",
            SupplierStatus::OnHold => "On hold",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    Draft,
    Pending,
    Approved,
    Received,
    Rejected,
}

impl OrderStatus {
    pub const fn label(self) -> &'static str {
        match self {
            OrderStatus::Draft => "Draft",
            OrderStatus::Pending => "Pending",
            OrderStatus::Approved => "Approved",
            OrderStatus::Received => "Received",
            OrderStatus::Rejected => "Rejected",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            OrderStatus::Draft => "draft",
            OrderStatus::Pending => "pending",
            OrderStatus::Approved => "approved",
            OrderStatus::Received => "received",
            OrderStatus::Rejected => "rejected",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceStatus {
    Unpaid,
    Paid,
    Overdue,
}

impl InvoiceStatus {
    pub const fn label(self) -> &'static str {
        match self {
            InvoiceStatus::Unpaid => "Unpaid",
            InvoiceStatus::Paid => "Paid",
            InvoiceStatus::Overdue => "Overdue",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderFilter {
    All,
    Pending,
    Approved,
    Received,
    Rejected,
}

impl OrderFilter {
    pub const ALL: [OrderFilter; 5] = [
        OrderFilter::All,
        OrderFilter::Pending,
        OrderFilter::Approved,
        OrderFilter::Received,
        OrderFilter::Rejected,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            OrderFilter::All => "all",
            OrderFilter::Pending => "pending",
            OrderFilter::Approved => "approved",
            OrderFilter::Received => "received",
            OrderFilter::Rejected => "rejected",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            OrderFilter::All => "All",
            OrderFilter::Pending => "Pending",
            OrderFilter::Approved => "Approved",
            OrderFilter::Received => "Received",
            OrderFilter::Rejected => "Rejected",
        }
    }

    fn matches(self, status: OrderStatus) -> bool {
        match self {
            OrderFilter::All => true,
            OrderFilter::Pending => status == OrderStatus::Pending,
            OrderFilter::Approved => status == OrderStatus::Approved,
            OrderFilter::Received => status == OrderStatus::Received,
            OrderFilter::Rejected => status == OrderStatus::Rejected,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|filter| filter.key() == raw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InventoryFilter {
    All,
    LowStock,
    Healthy,
}

impl InventoryFilter {
    pub const ALL: [InventoryFilter; 3] = [
        InventoryFilter::All,
        InventoryFilter::LowStock,
        InventoryFilter::Healthy,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            InventoryFilter::All => "all",
            InventoryFilter::LowStock => "low-stock",
            InventoryFilter::Healthy => "healthy",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            InventoryFilter::All => "All",
            InventoryFilter::LowStock => "Low stock",
            InventoryFilter::Healthy => "Healthy",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|filter| filter.key() == raw)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceFilter {
    All,
    Unpaid,
    Overdue,
    Paid,
}

impl InvoiceFilter {
    pub const ALL: [InvoiceFilter; 4] = [
        InvoiceFilter::All,
        InvoiceFilter::Unpaid,
        InvoiceFilter::Overdue,
        InvoiceFilter::Paid,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            InvoiceFilter::All => "all",
            InvoiceFilter::Unpaid => "unpaid",
            InvoiceFilter::Overdue => "overdue",
            InvoiceFilter::Paid => "paid",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            InvoiceFilter::All => "All",
            InvoiceFilter::Unpaid => "Unpaid",
            InvoiceFilter::Overdue => "Overdue",
            InvoiceFilter::Paid => "Paid",
        }
    }

    fn matches(self, status: InvoiceStatus) -> bool {
        match self {
            InvoiceFilter::All => true,
            InvoiceFilter::Unpaid => status == InvoiceStatus::Unpaid,
            InvoiceFilter::Overdue => status == InvoiceStatus::Overdue,
            InvoiceFilter::Paid => status == InvoiceStatus::Paid,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|filter| filter.key() == raw)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Supplier {
    pub id: String,
    pub name: String,
    pub contact: String,
    pub email: String,
    pub category: String,
    pub terms: String,
    pub status: SupplierStatus,
    pub on_time: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InventoryItem {
    pub id: String,
    pub name: String,
    pub category: String,
    pub warehouse: String,
    pub on_hand: u32,
    pub reorder_level: u32,
    pub unit_cost_cents: u32,
}

impl InventoryItem {
    pub fn is_low_stock(&self) -> bool {
        self.on_hand < self.reorder_level
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PurchaseOrder {
    pub id: String,
    pub supplier_id: String,
    pub item_id: String,
    pub quantity: u32,
    pub unit_cost_cents: u32,
    pub status: OrderStatus,
    pub created: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Invoice {
    pub id: String,
    pub customer: String,
    pub order_ref: String,
    pub amount_cents: u32,
    pub status: InvoiceStatus,
    pub due: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: u64,
    pub time: String,
    pub actor: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewOrderDialog {
    pub supplier_id: String,
    pub item_id: String,
    pub quantity: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErpApp {
    pub(crate) section: Section,
    pub(crate) suppliers: Vec<Supplier>,
    pub(crate) inventory: Vec<InventoryItem>,
    pub(crate) orders: Vec<PurchaseOrder>,
    pub(crate) invoices: Vec<Invoice>,
    pub(crate) audit: Vec<AuditEntry>,
    pub(crate) next_order_seq: u32,
    pub(crate) next_audit_seq: u64,
    pub(crate) dialog: Option<NewOrderDialog>,
    pub(crate) order_search: String,
    pub(crate) order_filter: OrderFilter,
    pub(crate) inventory_search: String,
    pub(crate) inventory_filter: InventoryFilter,
    pub(crate) invoice_search: String,
    pub(crate) invoice_filter: InvoiceFilter,
    pub(crate) selected_order: Option<String>,
    pub(crate) selected_item: Option<String>,
    pub(crate) selected_invoice: Option<String>,
    pub(crate) auto_reorder: bool,
    pub(crate) approval_threshold_cents: u32,
}

impl ErpApp {
    /// Builds the deterministic seeded ERP state.
    pub fn seeded() -> Self {
        let suppliers = vec![
            Supplier {
                id: "sup-atlas".into(),
                name: "Atlas Components".into(),
                contact: "Maya Chen".into(),
                email: "maya@atlas-components.example".into(),
                category: "Electronics".into(),
                terms: "Net 30".into(),
                status: SupplierStatus::Active,
                on_time: 96,
            },
            Supplier {
                id: "sup-nordic".into(),
                name: "Nordic Parts".into(),
                contact: "Jonas Berg".into(),
                email: "jonas@nordic-parts.example".into(),
                category: "Hardware".into(),
                terms: "Net 15".into(),
                status: SupplierStatus::Active,
                on_time: 91,
            },
            Supplier {
                id: "sup-pacific".into(),
                name: "Pacific Packaging".into(),
                contact: "Lena Ortiz".into(),
                email: "lena@pacific-pack.example".into(),
                category: "Packaging".into(),
                terms: "Net 30".into(),
                status: SupplierStatus::OnHold,
                on_time: 82,
            },
            Supplier {
                id: "sup-summit".into(),
                name: "Summit Logistics".into(),
                contact: "Avery Patel".into(),
                email: "avery@summit-logistics.example".into(),
                category: "Logistics".into(),
                terms: "Net 45".into(),
                status: SupplierStatus::Active,
                on_time: 94,
            },
        ];

        let inventory = vec![
            InventoryItem {
                id: "SKU-1001".into(),
                name: "Control board C".into(),
                category: "Electronics".into(),
                warehouse: "WH-A".into(),
                on_hand: 42,
                reorder_level: 60,
                unit_cost_cents: 4800,
            },
            InventoryItem {
                id: "SKU-1002".into(),
                name: "Brushless motor 24V".into(),
                category: "Electronics".into(),
                warehouse: "WH-A".into(),
                on_hand: 128,
                reorder_level: 80,
                unit_cost_cents: 7600,
            },
            InventoryItem {
                id: "SKU-1003".into(),
                name: "Aluminum housing".into(),
                category: "Hardware".into(),
                warehouse: "WH-B".into(),
                on_hand: 18,
                reorder_level: 40,
                unit_cost_cents: 3200,
            },
            InventoryItem {
                id: "SKU-1004".into(),
                name: "Shipping carton L".into(),
                category: "Packaging".into(),
                warehouse: "WH-C".into(),
                on_hand: 640,
                reorder_level: 200,
                unit_cost_cents: 180,
            },
            InventoryItem {
                id: "SKU-1005".into(),
                name: "Power supply 120W".into(),
                category: "Electronics".into(),
                warehouse: "WH-B".into(),
                on_hand: 24,
                reorder_level: 30,
                unit_cost_cents: 5400,
            },
            InventoryItem {
                id: "SKU-1006".into(),
                name: "Thermal pad".into(),
                category: "Hardware".into(),
                warehouse: "WH-C".into(),
                on_hand: 310,
                reorder_level: 100,
                unit_cost_cents: 250,
            },
        ];

        let orders = vec![
            PurchaseOrder {
                id: "PO-1041".into(),
                supplier_id: "sup-atlas".into(),
                item_id: "SKU-1001".into(),
                quantity: 80,
                unit_cost_cents: 4800,
                status: OrderStatus::Pending,
                created: "2027-01-02".into(),
            },
            PurchaseOrder {
                id: "PO-1040".into(),
                supplier_id: "sup-nordic".into(),
                item_id: "SKU-1002".into(),
                quantity: 50,
                unit_cost_cents: 7600,
                status: OrderStatus::Approved,
                created: "2027-01-01".into(),
            },
            PurchaseOrder {
                id: "PO-1039".into(),
                supplier_id: "sup-atlas".into(),
                item_id: "SKU-1005".into(),
                quantity: 60,
                unit_cost_cents: 5400,
                status: OrderStatus::Pending,
                created: "2027-01-01".into(),
            },
            PurchaseOrder {
                id: "PO-1038".into(),
                supplier_id: "sup-pacific".into(),
                item_id: "SKU-1004".into(),
                quantity: 500,
                unit_cost_cents: 180,
                status: OrderStatus::Received,
                created: "2026-12-28".into(),
            },
            PurchaseOrder {
                id: "PO-1037".into(),
                supplier_id: "sup-nordic".into(),
                item_id: "SKU-1003".into(),
                quantity: 100,
                unit_cost_cents: 3200,
                status: OrderStatus::Approved,
                created: "2026-12-27".into(),
            },
            PurchaseOrder {
                id: "PO-1036".into(),
                supplier_id: "sup-pacific".into(),
                item_id: "SKU-1004".into(),
                quantity: 400,
                unit_cost_cents: 180,
                status: OrderStatus::Rejected,
                created: "2026-12-22".into(),
            },
        ];

        let invoices = vec![
            Invoice {
                id: "INV-2041".into(),
                customer: "Northwind Retail".into(),
                order_ref: "SO-3021".into(),
                amount_cents: 1_248_000,
                status: InvoiceStatus::Unpaid,
                due: "2027-01-18".into(),
            },
            Invoice {
                id: "INV-2040".into(),
                customer: "Contoso Mfg.".into(),
                order_ref: "SO-3018".into(),
                amount_cents: 896_000,
                status: InvoiceStatus::Overdue,
                due: "2026-12-29".into(),
            },
            Invoice {
                id: "INV-2039".into(),
                customer: "Globex Distribution".into(),
                order_ref: "SO-3014".into(),
                amount_cents: 432_000,
                status: InvoiceStatus::Paid,
                due: "2027-01-05".into(),
            },
            Invoice {
                id: "INV-2038".into(),
                customer: "Initech Labs".into(),
                order_ref: "SO-3011".into(),
                amount_cents: 1_520_000,
                status: InvoiceStatus::Overdue,
                due: "2026-12-24".into(),
            },
            Invoice {
                id: "INV-2037".into(),
                customer: "Umbrella Supply".into(),
                order_ref: "SO-3008".into(),
                amount_cents: 275_000,
                status: InvoiceStatus::Unpaid,
                due: "2027-01-25".into(),
            },
        ];

        let audit = vec![
            AuditEntry {
                id: 105,
                time: "10:20".into(),
                actor: "Avery Patel".into(),
                message: "Approved PO-1040 for Nordic Parts".into(),
            },
            AuditEntry {
                id: 104,
                time: "09:45".into(),
                actor: "Avery Patel".into(),
                message: "Marked invoice INV-2039 as paid".into(),
            },
            AuditEntry {
                id: 103,
                time: "09:10".into(),
                actor: "Jordan Lee".into(),
                message: "Adjusted SKU-1003 stock by -6".into(),
            },
            AuditEntry {
                id: 102,
                time: "Yesterday".into(),
                actor: "Avery Patel".into(),
                message: "Received PO-1038 into WH-C".into(),
            },
            AuditEntry {
                id: 101,
                time: "Dec 30".into(),
                actor: "Avery Patel".into(),
                message: "Put Pacific Packaging on hold".into(),
            },
        ];

        Self {
            section: Section::Overview,
            suppliers,
            inventory,
            orders,
            invoices,
            audit,
            next_order_seq: 1042,
            next_audit_seq: 106,
            dialog: None,
            order_search: String::new(),
            order_filter: OrderFilter::All,
            inventory_search: String::new(),
            inventory_filter: InventoryFilter::All,
            invoice_search: String::new(),
            invoice_filter: InvoiceFilter::All,
            selected_order: Some("PO-1041".into()),
            selected_item: Some("SKU-1001".into()),
            selected_invoice: Some("INV-2040".into()),
            auto_reorder: true,
            approval_threshold_cents: 500_000,
        }
    }

    /// Selects the initial page (builder helper for snapshots and hosts).
    pub fn with_section(mut self, section: Section) -> Self {
        self.section = section;
        self
    }

    /// Opens the new-order dialog (builder helper for snapshots/hosts).
    pub fn with_new_order_dialog(mut self) -> Self {
        self.open_new_order(None, None, "50".into());
        self
    }

    pub(crate) fn supplier(&self, id: &str) -> Option<&Supplier> {
        self.suppliers.iter().find(|supplier| supplier.id == id)
    }

    pub(crate) fn item(&self, id: &str) -> Option<&InventoryItem> {
        self.inventory.iter().find(|item| item.id == id)
    }

    pub(crate) fn order(&self, id: &str) -> Option<&PurchaseOrder> {
        self.orders.iter().find(|order| order.id == id)
    }

    pub(crate) fn invoice(&self, id: &str) -> Option<&Invoice> {
        self.invoices.iter().find(|invoice| invoice.id == id)
    }

    pub(crate) fn filtered_orders(&self) -> Vec<&PurchaseOrder> {
        let query = self.order_search.trim().to_ascii_lowercase();
        self.orders
            .iter()
            .filter(|order| self.order_filter.matches(order.status))
            .filter(|order| {
                if query.is_empty() {
                    return true;
                }
                let supplier = self
                    .supplier(&order.supplier_id)
                    .map(|value| value.name.as_str())
                    .unwrap_or(&order.supplier_id);
                let item = self
                    .item(&order.item_id)
                    .map(|value| value.name.as_str())
                    .unwrap_or(&order.item_id);
                order.id.to_ascii_lowercase().contains(&query)
                    || supplier.to_ascii_lowercase().contains(&query)
                    || item.to_ascii_lowercase().contains(&query)
                    || order.status.label().to_ascii_lowercase().contains(&query)
            })
            .collect()
    }

    pub(crate) fn filtered_inventory(&self) -> Vec<&InventoryItem> {
        let query = self.inventory_search.trim().to_ascii_lowercase();
        self.inventory
            .iter()
            .filter(|item| match self.inventory_filter {
                InventoryFilter::All => true,
                InventoryFilter::LowStock => item.is_low_stock(),
                InventoryFilter::Healthy => !item.is_low_stock(),
            })
            .filter(|item| {
                query.is_empty()
                    || item.id.to_ascii_lowercase().contains(&query)
                    || item.name.to_ascii_lowercase().contains(&query)
                    || item.category.to_ascii_lowercase().contains(&query)
                    || item.warehouse.to_ascii_lowercase().contains(&query)
            })
            .collect()
    }

    pub(crate) fn filtered_invoices(&self) -> Vec<&Invoice> {
        let query = self.invoice_search.trim().to_ascii_lowercase();
        self.invoices
            .iter()
            .filter(|invoice| self.invoice_filter.matches(invoice.status))
            .filter(|invoice| {
                query.is_empty()
                    || invoice.id.to_ascii_lowercase().contains(&query)
                    || invoice.customer.to_ascii_lowercase().contains(&query)
                    || invoice.order_ref.to_ascii_lowercase().contains(&query)
                    || invoice.status.label().to_ascii_lowercase().contains(&query)
            })
            .collect()
    }

    pub(crate) fn low_stock_items(&self) -> Vec<&InventoryItem> {
        self.inventory
            .iter()
            .filter(|item| item.is_low_stock())
            .collect()
    }

    pub(crate) fn pending_orders(&self) -> Vec<&PurchaseOrder> {
        self.orders
            .iter()
            .filter(|order| order.status == OrderStatus::Pending)
            .collect()
    }

    pub(crate) fn inventory_value_cents(&self) -> u64 {
        self.inventory
            .iter()
            .map(|item| u64::from(item.on_hand) * u64::from(item.unit_cost_cents))
            .sum()
    }

    pub(crate) fn outstanding_invoice_cents(&self) -> u64 {
        self.invoices
            .iter()
            .filter(|invoice| invoice.status != InvoiceStatus::Paid)
            .map(|invoice| u64::from(invoice.amount_cents))
            .sum()
    }

    /// Warehouse inventory value in dollars, used by the overview chart.
    pub(crate) fn warehouse_chart(&self) -> (String, String) {
        let mut values = [0u64; 3];
        for item in &self.inventory {
            let index = match item.warehouse.as_str() {
                "WH-B" => 1,
                "WH-C" => 2,
                _ => 0,
            };
            values[index] += u64::from(item.on_hand) * u64::from(item.unit_cost_cents);
        }
        let csv = values
            .iter()
            .map(|value| format!("{:.0}", *value as f64 / 100.0))
            .collect::<Vec<_>>()
            .join(",");
        (csv, "labels=WH-A,WH-B,WH-C".into())
    }

    /// Purchase spend by supplier in dollars, used by the overview chart.
    pub(crate) fn supplier_spend_chart(&self) -> (String, String, Vec<(String, u64)>) {
        let mut values: Vec<(String, u64)> = self
            .suppliers
            .iter()
            .map(|supplier| (supplier.name.clone(), 0))
            .collect();
        for order in &self.orders {
            if order.status == OrderStatus::Rejected {
                continue;
            }
            if let Some((_, total)) = values.iter_mut().find(|(name, _)| {
                self.supplier(&order.supplier_id)
                    .is_some_and(|s| s.name == *name)
            }) {
                *total += u64::from(order.quantity) * u64::from(order.unit_cost_cents);
            }
        }
        let csv = values
            .iter()
            .map(|(_, value)| format!("{:.0}", *value as f64 / 100.0))
            .collect::<Vec<_>>()
            .join(",");
        let labels = self
            .suppliers
            .iter()
            .map(|supplier| {
                supplier
                    .name
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(",");
        (csv, format!("labels={labels}"), values)
    }

    pub(crate) fn total(&self, order: &PurchaseOrder) -> u64 {
        u64::from(order.quantity) * u64::from(order.unit_cost_cents)
    }

    fn log_audit(&mut self, message: impl Into<String>) {
        let id = self.next_audit_seq;
        self.next_audit_seq += 1;
        self.audit.insert(
            0,
            AuditEntry {
                id,
                time: "Just now".into(),
                actor: "Avery Patel".into(),
                message: message.into(),
            },
        );
        if self.audit.len() > 50 {
            self.audit.truncate(50);
        }
    }

    fn open_new_order(
        &mut self,
        supplier_id: Option<String>,
        item_id: Option<String>,
        qty: String,
    ) {
        let supplier_id = supplier_id
            .filter(|id| self.supplier(id).is_some())
            .or_else(|| self.suppliers.first().map(|supplier| supplier.id.clone()))
            .unwrap_or_default();
        let item_id = item_id
            .filter(|id| self.item(id).is_some())
            .or_else(|| self.inventory.first().map(|item| item.id.clone()))
            .unwrap_or_default();
        self.dialog = Some(NewOrderDialog {
            supplier_id,
            item_id,
            quantity: qty,
            error: None,
        });
    }

    fn open_restock_dialog(&mut self, item_id: &str) -> Result<TransitionOutcome, UserError> {
        let Some(item) = self.item(item_id).cloned() else {
            return Err(UserError::not_found(format!("item {item_id} not found")));
        };
        let needed = item
            .reorder_level
            .saturating_mul(2)
            .saturating_sub(item.on_hand)
            .clamp(10, 500);
        let supplier_id = self
            .suppliers
            .iter()
            .find(|supplier| {
                supplier.category == item.category && supplier.status == SupplierStatus::Active
            })
            .or_else(|| {
                self.suppliers
                    .iter()
                    .find(|supplier| supplier.status == SupplierStatus::Active)
            })
            .map(|supplier| supplier.id.clone());
        self.open_new_order(supplier_id, Some(item.id), needed.to_string());
        Ok(TransitionOutcome::ok(json!({ "dialog": "new_order" })).undoable(false))
    }

    fn create_order(
        &mut self,
        supplier_id: &str,
        item_id: &str,
        quantity: u32,
    ) -> Result<TransitionOutcome, UserError> {
        if !(1..=500).contains(&quantity) {
            return Err(UserError::invalid_input(
                "quantity must be between 1 and 500",
            ));
        }
        if self.supplier(supplier_id).is_none() {
            return Err(UserError::not_found(format!(
                "supplier {supplier_id} not found"
            )));
        }
        let Some(item) = self.item(item_id).cloned() else {
            return Err(UserError::not_found(format!("item {item_id} not found")));
        };
        let unit_cost_cents = item.unit_cost_cents;
        let total_cents = quantity.saturating_mul(unit_cost_cents);
        let status = if total_cents >= self.approval_threshold_cents {
            OrderStatus::Pending
        } else {
            OrderStatus::Approved
        };
        let mut id = format!("PO-{}", self.next_order_seq);
        while self.order(&id).is_some() {
            self.next_order_seq += 1;
            id = format!("PO-{}", self.next_order_seq);
        }
        self.next_order_seq += 1;
        self.orders.insert(
            0,
            PurchaseOrder {
                id: id.clone(),
                supplier_id: supplier_id.to_string(),
                item_id: item_id.to_string(),
                quantity,
                unit_cost_cents,
                status,
                created: "2027-01-02".into(),
            },
        );
        self.selected_order = Some(id.clone());
        self.log_audit(format!(
            "Created {id} for {} units of {item_id} ({})",
            quantity,
            status.label()
        ));
        Ok(
            TransitionOutcome::ok(json!({ "id": id, "status": status.key() }))
                .with_delta(json!({ "order": id }))
                .undoable(true),
        )
    }

    fn approve_order(&mut self, id: &str) -> Result<TransitionOutcome, UserError> {
        let order = self
            .orders
            .iter_mut()
            .find(|order| order.id == id)
            .ok_or_else(|| UserError::not_found(format!("order {id} not found")))?;
        if order.status != OrderStatus::Pending {
            return Err(UserError::invalid("only pending orders can be approved"));
        }
        order.status = OrderStatus::Approved;
        self.log_audit(format!("Approved {id}"));
        Ok(
            TransitionOutcome::ok(json!({ "id": id, "status": "approved" }))
                .with_delta(json!({ "order": id }))
                .undoable(true),
        )
    }

    fn reject_order(&mut self, id: &str) -> Result<TransitionOutcome, UserError> {
        let order = self
            .orders
            .iter_mut()
            .find(|order| order.id == id)
            .ok_or_else(|| UserError::not_found(format!("order {id} not found")))?;
        if order.status != OrderStatus::Pending {
            return Err(UserError::invalid("only pending orders can be rejected"));
        }
        order.status = OrderStatus::Rejected;
        self.log_audit(format!("Rejected {id}"));
        Ok(
            TransitionOutcome::ok(json!({ "id": id, "status": "rejected" }))
                .with_delta(json!({ "order": id }))
                .undoable(true),
        )
    }

    fn receive_order(&mut self, id: &str) -> Result<TransitionOutcome, UserError> {
        let Some(index) = self.orders.iter().position(|order| order.id == id) else {
            return Err(UserError::not_found(format!("order {id} not found")));
        };
        if self.orders[index].status != OrderStatus::Approved {
            return Err(UserError::invalid("only approved orders can be received"));
        }
        let item_id = self.orders[index].item_id.clone();
        let quantity = self.orders[index].quantity;
        let Some(item) = self.inventory.iter_mut().find(|item| item.id == item_id) else {
            return Err(UserError::not_found(format!("item {item_id} not found")));
        };
        item.on_hand = item.on_hand.saturating_add(quantity);
        let warehouse = item.warehouse.clone();
        self.orders[index].status = OrderStatus::Received;
        self.log_audit(format!(
            "Received {id}: +{quantity} {item_id} into {warehouse}"
        ));
        Ok(
            TransitionOutcome::ok(
                json!({ "id": id, "status": "received", "warehouse": warehouse }),
            )
            .with_delta(json!({ "order": id, "item": item_id }))
            .undoable(true),
        )
    }

    fn pay_invoice(&mut self, id: &str) -> Result<TransitionOutcome, UserError> {
        let invoice = self
            .invoices
            .iter_mut()
            .find(|invoice| invoice.id == id)
            .ok_or_else(|| UserError::not_found(format!("invoice {id} not found")))?;
        if invoice.status == InvoiceStatus::Paid {
            return Err(UserError::invalid("invoice is already paid"));
        }
        invoice.status = InvoiceStatus::Paid;
        self.log_audit(format!("Marked invoice {id} as paid"));
        Ok(TransitionOutcome::ok(json!({ "id": id, "status": "paid" }))
            .with_delta(json!({ "invoice": id }))
            .undoable(true))
    }

    fn adjust_stock(&mut self, item_id: &str, delta: i64) -> Result<TransitionOutcome, UserError> {
        if delta == 0 || delta.abs() > 500 {
            return Err(UserError::invalid_input(
                "stock adjustment must be between -500 and 500 and non-zero",
            ));
        }
        let Some(item) = self.inventory.iter_mut().find(|item| item.id == item_id) else {
            return Err(UserError::not_found(format!("item {item_id} not found")));
        };
        let next = i64::from(item.on_hand) + delta;
        if next < 0 {
            return Err(UserError::invalid("stock cannot be negative"));
        }
        item.on_hand = next as u32;
        let on_hand = item.on_hand;
        self.log_audit(format!("Adjusted {item_id} stock by {delta:+}"));
        Ok(
            TransitionOutcome::ok(json!({ "id": item_id, "on_hand": on_hand }))
                .with_delta(json!({ "item": item_id }))
                .undoable(true),
        )
    }

    fn set_dialog_option(&mut self, supplier_id: Option<&str>, item_id: Option<&str>) -> bool {
        let Some(dialog) = self.dialog.as_mut() else {
            return false;
        };
        if let Some(supplier_id) = supplier_id {
            if self
                .suppliers
                .iter()
                .any(|supplier| supplier.id == supplier_id)
            {
                dialog.supplier_id = supplier_id.to_string();
                dialog.error = None;
                return true;
            }
        }
        if let Some(item_id) = item_id {
            if self.inventory.iter().any(|item| item.id == item_id) {
                dialog.item_id = item_id.to_string();
                dialog.error = None;
                return true;
            }
        }
        false
    }

    fn adjust_dialog_quantity(&mut self, update: impl FnOnce(u32) -> u32) -> bool {
        let Some(dialog) = self.dialog.as_mut() else {
            return false;
        };
        let current = dialog.quantity.trim().parse::<u32>().unwrap_or(1);
        let next = update(current).clamp(1, 500);
        dialog.quantity = next.to_string();
        dialog.error = None;
        true
    }

    fn submit_dialog(&mut self) -> TransitionOutcome {
        let Some(dialog) = self.dialog.clone() else {
            return TransitionOutcome::ok(json!({ "saved": false })).undoable(false);
        };
        let quantity = match dialog.quantity.trim().parse::<u32>() {
            Ok(quantity) if (1..=500).contains(&quantity) => quantity,
            _ => {
                if let Some(current) = self.dialog.as_mut() {
                    current.error = Some("Quantity must be between 1 and 500.".into());
                }
                return TransitionOutcome::ok(json!({ "saved": false })).undoable(false);
            }
        };
        self.dialog = None;
        match self.create_order(&dialog.supplier_id, &dialog.item_id, quantity) {
            Ok(outcome) => outcome,
            Err(error) => {
                self.dialog = Some(NewOrderDialog {
                    error: Some(error.message),
                    ..dialog
                });
                TransitionOutcome::ok(json!({ "saved": false })).undoable(false)
            }
        }
    }
}

impl AppInit for ErpApp {
    fn init(_cx: &mut Ctx<'_>) -> Self {
        Self::seeded()
    }
}

impl App for ErpApp {
    fn name(&self) -> &'static str {
        "Atlas ERP"
    }

    fn view(&self) -> SemanticTree {
        self.build_tree()
    }

    fn describe(&self) -> Value {
        json!({
            "screen": self.section.label(),
            "section": self.section.key(),
            "state": {
                "pending_orders": self.pending_orders().len(),
                "low_stock": self.low_stock_items().len(),
                "unpaid_invoices": self.invoices.iter().filter(|invoice| invoice.status != InvoiceStatus::Paid).count(),
                "dialog": self.dialog.as_ref().map(|dialog| json!({
                    "name": "NewOrder",
                    "supplier_id": dialog.supplier_id,
                    "item_id": dialog.item_id,
                    "quantity": dialog.quantity,
                })),
            }
        })
    }

    fn state(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    fn snapshot(&self) -> Value {
        self.state()
    }

    fn restore(&mut self, snapshot: Value) -> Result<(), UserError> {
        *self = serde_json::from_value(snapshot)
            .map_err(|error| UserError::internal(format!("restore failed: {error}")))?;
        Ok(())
    }

    fn capabilities(&self) -> Vec<IntentSpec> {
        vec![
            IntentSpec::new(
                "erp_create_order",
                "Create purchase order",
                "Create a purchase order. Orders at or above the approval threshold need approval; smaller orders are auto-approved.",
            )
            .schema(json!({
                "type": "object",
                "properties": {
                    "supplier_id": { "type": "string" },
                    "item_id": { "type": "string" },
                    "quantity": { "type": "integer", "minimum": 1, "maximum": 500 }
                },
                "required": ["supplier_id", "item_id", "quantity"],
                "additionalProperties": false
            }))
            .risk(Risk::Write)
            .confirm(Confirm::Never)
            .undoable(true)
            .maps_to("erp/purchasing#create"),
            IntentSpec::new("erp_approve_order", "Approve order", "Approve a pending purchase order.")
                .schema(json!({
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"],
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .confirm(Confirm::Never)
                .undoable(true)
                .maps_to("erp/purchasing#approve"),
            IntentSpec::new("erp_reject_order", "Reject order", "Reject a pending purchase order.")
                .schema(json!({
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"],
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .confirm(Confirm::Never)
                .undoable(true)
                .maps_to("erp/purchasing#reject"),
            IntentSpec::new("erp_receive_order", "Receive order", "Receive an approved order into inventory.")
                .schema(json!({
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"],
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .confirm(Confirm::Never)
                .undoable(true)
                .maps_to("erp/purchasing#receive"),
            IntentSpec::new("erp_pay_invoice", "Pay invoice", "Mark a customer invoice as paid.")
                .schema(json!({
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"],
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .confirm(Confirm::Never)
                .undoable(true)
                .maps_to("erp/invoices#pay"),
            IntentSpec::new("erp_adjust_stock", "Adjust stock", "Adjust on-hand stock for an inventory item.")
                .schema(json!({
                    "type": "object",
                    "properties": {
                        "item_id": { "type": "string" },
                        "delta": { "type": "integer", "minimum": -500, "maximum": 500 }
                    },
                    "required": ["item_id", "delta"],
                    "additionalProperties": false
                }))
                .risk(Risk::Write)
                .confirm(Confirm::Never)
                .undoable(true)
                .maps_to("erp/inventory#adjust"),
        ]
    }

    fn invoke(
        &mut self,
        intent: &str,
        input: Value,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        let required_str = |key: &str| -> Result<String, UserError> {
            input
                .get(key)
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(ToOwned::to_owned)
                .ok_or_else(|| {
                    UserError::invalid_input(format!("`{key}` must be a non-empty string"))
                })
        };
        match intent {
            "erp_create_order" => {
                let supplier_id = required_str("supplier_id")?;
                let item_id = required_str("item_id")?;
                let quantity = input
                    .get("quantity")
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| UserError::invalid_input("`quantity` must be an integer"))?;
                self.create_order(&supplier_id, &item_id, quantity)
            }
            "erp_approve_order" => self.approve_order(&required_str("id")?),
            "erp_reject_order" => self.reject_order(&required_str("id")?),
            "erp_receive_order" => self.receive_order(&required_str("id")?),
            "erp_pay_invoice" => self.pay_invoice(&required_str("id")?),
            "erp_adjust_stock" => {
                let item_id = required_str("item_id")?;
                let delta = input
                    .get("delta")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| UserError::invalid_input("`delta` must be an integer"))?;
                self.adjust_stock(&item_id, delta)
            }
            other => Err(UserError::unknown_intent(other)),
        }
    }

    fn on_event(
        &mut self,
        _event: HostEvent,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        Ok(TransitionOutcome::unit())
    }

    fn transitions_are_atomic(&self) -> bool {
        true
    }

    fn act(
        &mut self,
        node: &str,
        action: Action,
        arg: Option<&str>,
        _cx: &mut Ctx<'_>,
    ) -> Result<TransitionOutcome, UserError> {
        let need_arg = || arg.ok_or_else(|| UserError::missing_arg(node, action));
        if action == Action::Close && (node == "erp/dialog" || node == "erp/dialog/close") {
            self.dialog = None;
            return Ok(TransitionOutcome::ok(json!({ "closed": true })).undoable(false));
        }
        match action {
            Action::Click => {
                if let Some(raw) = node.strip_prefix("erp/nav/") {
                    let section =
                        Section::parse(raw).ok_or_else(|| UserError::unknown_node(node))?;
                    self.section = section;
                    return Ok(
                        TransitionOutcome::ok(json!({ "section": section.key() })).undoable(false)
                    );
                }
                if node == "erp/appbar/activity" {
                    self.section = Section::Activity;
                    return Ok(
                        TransitionOutcome::ok(json!({ "section": "activity" })).undoable(false)
                    );
                }
                if node == "erp/appbar/settings" {
                    self.section = Section::Settings;
                    return Ok(
                        TransitionOutcome::ok(json!({ "section": "settings" })).undoable(false)
                    );
                }
                if node == "erp/overview/review-orders" {
                    self.section = Section::Purchasing;
                    return Ok(
                        TransitionOutcome::ok(json!({ "section": "purchasing" })).undoable(false)
                    );
                }
                if node == "erp/overview/view-stock" {
                    self.section = Section::Inventory;
                    return Ok(
                        TransitionOutcome::ok(json!({ "section": "inventory" })).undoable(false)
                    );
                }
                if let Some(raw) = node.strip_prefix("erp/orders/filter/") {
                    let filter =
                        OrderFilter::parse(raw).ok_or_else(|| UserError::unknown_node(node))?;
                    self.order_filter = filter;
                    return Ok(
                        TransitionOutcome::ok(json!({ "filter": filter.key() })).undoable(false)
                    );
                }
                if node == "erp/orders/new" {
                    self.open_new_order(None, None, "50".into());
                    return Ok(
                        TransitionOutcome::ok(json!({ "dialog": "new_order" })).undoable(false)
                    );
                }
                if let Some(id) = node.strip_prefix("erp/orders/row/") {
                    if self.order(id).is_none() {
                        return Err(UserError::not_found(format!("order {id} not found")));
                    }
                    self.section = Section::Purchasing;
                    self.selected_order = Some(id.to_string());
                    return Ok(
                        TransitionOutcome::ok(json!({ "selected_order": id })).undoable(false)
                    );
                }
                if let Some(id) = node.strip_prefix("erp/orders/approve/") {
                    return self.approve_order(id);
                }
                if let Some(id) = node.strip_prefix("erp/orders/reject/") {
                    return self.reject_order(id);
                }
                if let Some(id) = node.strip_prefix("erp/orders/receive/") {
                    return self.receive_order(id);
                }
                if node == "erp/orders/detail-close" {
                    self.selected_order = None;
                    return Ok(
                        TransitionOutcome::ok(json!({ "selected_order": null })).undoable(false)
                    );
                }
                if let Some(raw) = node.strip_prefix("erp/inventory/filter/") {
                    let filter =
                        InventoryFilter::parse(raw).ok_or_else(|| UserError::unknown_node(node))?;
                    self.inventory_filter = filter;
                    return Ok(
                        TransitionOutcome::ok(json!({ "filter": filter.key() })).undoable(false)
                    );
                }
                if let Some(id) = node.strip_prefix("erp/inventory/row/") {
                    if self.item(id).is_none() {
                        return Err(UserError::not_found(format!("item {id} not found")));
                    }
                    self.selected_item = Some(id.to_string());
                    return Ok(
                        TransitionOutcome::ok(json!({ "selected_item": id })).undoable(false)
                    );
                }
                if let Some(id) = node.strip_prefix("erp/inventory/increase/") {
                    return self.adjust_stock(id, 10);
                }
                if let Some(id) = node.strip_prefix("erp/inventory/decrease/") {
                    return self.adjust_stock(id, -10);
                }
                if let Some(id) = node.strip_prefix("erp/inventory/restock/") {
                    return self.open_restock_dialog(id);
                }
                if let Some(raw) = node.strip_prefix("erp/invoices/filter/") {
                    let filter =
                        InvoiceFilter::parse(raw).ok_or_else(|| UserError::unknown_node(node))?;
                    self.invoice_filter = filter;
                    return Ok(
                        TransitionOutcome::ok(json!({ "filter": filter.key() })).undoable(false)
                    );
                }
                if let Some(id) = node.strip_prefix("erp/invoices/row/") {
                    if self.invoice(id).is_none() {
                        return Err(UserError::not_found(format!("invoice {id} not found")));
                    }
                    self.selected_invoice = Some(id.to_string());
                    return Ok(
                        TransitionOutcome::ok(json!({ "selected_invoice": id })).undoable(false)
                    );
                }
                if let Some(id) = node.strip_prefix("erp/invoices/pay/") {
                    return self.pay_invoice(id);
                }
                if let Some(id) = node.strip_prefix("erp/suppliers/order/") {
                    if self.supplier(id).is_none() {
                        return Err(UserError::not_found(format!("supplier {id} not found")));
                    }
                    let item_id = self.inventory.first().map(|item| item.id.clone());
                    self.open_new_order(Some(id.to_string()), item_id, "50".into());
                    return Ok(
                        TransitionOutcome::ok(json!({ "dialog": "new_order" })).undoable(false)
                    );
                }
                if node == "erp/settings/auto-reorder" {
                    self.auto_reorder = !self.auto_reorder;
                    return Ok(
                        TransitionOutcome::ok(json!({ "auto_reorder": self.auto_reorder }))
                            .undoable(false),
                    );
                }
                if node == "erp/dialog/cancel" || node == "erp/dialog/close" {
                    self.dialog = None;
                    return Ok(TransitionOutcome::ok(json!({ "cancelled": true })).undoable(false));
                }
                if node == "erp/dialog/qty-dec" {
                    self.adjust_dialog_quantity(|current| current.saturating_sub(10));
                    return Ok(
                        TransitionOutcome::ok(json!({ "dialog": "new_order" })).undoable(false)
                    );
                }
                if node == "erp/dialog/qty-inc" {
                    self.adjust_dialog_quantity(|current| current.saturating_add(10));
                    return Ok(
                        TransitionOutcome::ok(json!({ "dialog": "new_order" })).undoable(false)
                    );
                }
                if node == "erp/dialog/create" {
                    return Ok(self.submit_dialog());
                }
                if let Some(id) = node.strip_prefix("erp/dialog/supplier/") {
                    if self.set_dialog_option(Some(id), None) {
                        return Ok(
                            TransitionOutcome::ok(json!({ "dialog": "new_order" })).undoable(false)
                        );
                    }
                    return Err(UserError::not_found(format!("supplier {id} not found")));
                }
                if let Some(id) = node.strip_prefix("erp/dialog/item/") {
                    if self.set_dialog_option(None, Some(id)) {
                        return Ok(
                            TransitionOutcome::ok(json!({ "dialog": "new_order" })).undoable(false)
                        );
                    }
                    return Err(UserError::not_found(format!("item {id} not found")));
                }
            }
            Action::SetText => match node {
                "erp/orders/search" => {
                    self.order_search = need_arg()?.to_string();
                    return Ok(
                        TransitionOutcome::ok(json!({ "search": self.order_search }))
                            .undoable(false),
                    );
                }
                "erp/inventory/search" => {
                    self.inventory_search = need_arg()?.to_string();
                    return Ok(
                        TransitionOutcome::ok(json!({ "search": self.inventory_search }))
                            .undoable(false),
                    );
                }
                "erp/invoices/search" => {
                    self.invoice_search = need_arg()?.to_string();
                    return Ok(
                        TransitionOutcome::ok(json!({ "search": self.invoice_search }))
                            .undoable(false),
                    );
                }
                "erp/dialog/quantity" => {
                    if let Some(dialog) = self.dialog.as_mut() {
                        dialog.quantity = need_arg()?.to_string();
                        dialog.error = None;
                    }
                    return Ok(
                        TransitionOutcome::ok(json!({ "dialog": "new_order" })).undoable(false)
                    );
                }
                _ => {}
            },
            Action::SetValue => match node {
                "erp/dialog/quantity" => {
                    if let Some(dialog) = self.dialog.as_mut() {
                        dialog.quantity = need_arg()?.to_string();
                        dialog.error = None;
                    }
                    return Ok(
                        TransitionOutcome::ok(json!({ "dialog": "new_order" })).undoable(false)
                    );
                }
                "erp/settings/threshold" => {
                    let raw = need_arg()?.trim();
                    let dollars = raw.parse::<f64>().map_err(|_| {
                        UserError::invalid_input("approval threshold must be a number")
                    })?;
                    if !dollars.is_finite() || dollars < 0.0 {
                        return Err(UserError::invalid_input(
                            "approval threshold must be a non-negative number",
                        ));
                    }
                    self.approval_threshold_cents =
                        (dollars * 100.0).round().clamp(0.0, 10_000_000.0) as u32;
                    return Ok(TransitionOutcome::ok(json!({
                        "approval_threshold_cents": self.approval_threshold_cents
                    }))
                    .undoable(false));
                }
                _ => {}
            },
            Action::Close if node == "erp/dialog" => {
                self.dialog = None;
                return Ok(TransitionOutcome::ok(json!({ "closed": true })).undoable(false));
            }
            _ => {}
        }
        Err(UserError::unknown_node(node))
    }
}

/// Formats cents as a compact USD amount.
pub(crate) fn money(cents: u64) -> String {
    let dollars = cents / 100;
    let rem = cents % 100;
    let digits = dollars.to_string();
    let mut grouped = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("${grouped}.{rem:02}")
}

/// Renders the ERP state offscreen to an RGBA image.
pub fn render_snapshot(
    app: &ErpApp,
    scheme: ColorScheme,
    scale: f32,
) -> Result<RgbaImage, PaintError> {
    let mut renderer = NativeRenderer::new(app.view(), &Theme::zinc(), scheme, scale);
    renderer.render_to_image(WINDOW_SIZE, scale)
}

/// Launches the interactive native ERP window with an optional local control
/// server.
pub fn run_native_with_control(
    initial: ErpApp,
    scheme: ColorScheme,
    control: Option<ControlServerConfig>,
) -> Result<(), PlatformError> {
    let section = initial.section;
    let session = Session::launch(7, move |_cx| {
        let mut app = initial;
        app.section = section;
        app
    });
    let host = SessionHost::new(session, control);
    let options = RenderOptions {
        title: "Atlas ERP — Trel Native ERP Lite".to_string(),
        size: WINDOW_SIZE,
        theme: Theme::zinc(),
        scheme,
        interactive_motion: true,
        ..RenderOptions::default()
    };
    run_controller(Box::new(host), options)
}

/// Launches the interactive native ERP window.
pub fn run_native(initial: ErpApp, scheme: ColorScheme) -> Result<(), PlatformError> {
    run_native_with_control(initial, scheme, None)
}

/// Plays the deterministic demo script offscreen and records its frames.
pub fn run_demo(
    initial: ErpApp,
    scheme: ColorScheme,
    script_path: &Path,
    options: &DemoRecordOptions,
) -> Result<RecordOutput, String> {
    let script = DemoScript::from_file(script_path)?;
    let session = Session::launch(7, move |_cx| initial);
    let host = SessionHost::new(session, None);
    record_demo_script(host, &script, scheme, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use trel::test::TestApp;

    fn find_by_id<'a>(state: &'a Value, list: &str, id: &str) -> &'a Value {
        state[list]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap_or_else(|| panic!("missing {list} row {id}"))
    }

    #[test]
    fn seeded_state_and_every_section_are_schema_valid() {
        for section in Section::ALL {
            let mut app = ErpApp::seeded();
            app.section = section;
            let issues = validate_tree_props(&app.view());
            assert!(issues.is_empty(), "section {section:?} issues: {issues:#?}");
        }
        let mut dialog_app = ErpApp::seeded();
        dialog_app.section = Section::Purchasing;
        dialog_app.open_new_order(None, None, "50".into());
        let issues = validate_tree_props(&dialog_app.view());
        assert!(issues.is_empty(), "dialog issues: {issues:#?}");
    }

    #[test]
    fn nav_and_search_work() {
        let mut app = TestApp::new::<ErpApp>(7);
        app.act("erp/nav/purchasing", "click");
        assert_eq!(app.state()["section"], "purchasing");
        app.act_with("erp/orders/search", "set-text", "atlas");
        assert_eq!(app.state()["order_search"], "atlas");
        app.act("erp/orders/filter/pending", "click");
        app.expect_state(r#"order_filter == "pending""#);
    }

    #[test]
    fn order_lifecycle_updates_stock_and_is_undoable() {
        let mut app = TestApp::new::<ErpApp>(7);
        app.act("erp/nav/purchasing", "click");
        app.act("erp/orders/row/PO-1040", "click");
        let before = app.state()["inventory"][1]["on_hand"].as_u64().unwrap();
        app.act("erp/orders/receive/PO-1040", "click");
        let state = app.state();
        assert_eq!(
            find_by_id(&state, "inventory", "SKU-1002")["on_hand"],
            before + 50
        );
        assert_eq!(
            find_by_id(&state, "orders", "PO-1040")["status"],
            "received"
        );
        app.undo();
        let state = app.state();
        assert_eq!(
            find_by_id(&state, "inventory", "SKU-1002")["on_hand"],
            before
        );
        assert_eq!(
            find_by_id(&state, "orders", "PO-1040")["status"],
            "approved"
        );
    }

    #[test]
    fn create_order_dialog_validates_and_applies_threshold() {
        let mut app = TestApp::new::<ErpApp>(7);
        app.act("erp/nav/purchasing", "click");
        app.act("erp/orders/new", "click");
        app.act("erp/dialog/supplier/sup-atlas", "click");
        app.act("erp/dialog/item/SKU-1001", "click");
        app.act_with("erp/dialog/quantity", "set-value", "50");
        app.act("erp/dialog/create", "click");
        let state = app.state();
        assert_eq!(
            find_by_id(&state, "orders", "PO-1042")["status"],
            "approved"
        );
        assert_eq!(find_by_id(&state, "orders", "PO-1042")["quantity"], 50);
        assert_eq!(state["dialog"], Value::Null);

        app.act("erp/orders/new", "click");
        app.act("erp/dialog/item/SKU-1002", "click");
        app.act_with("erp/dialog/quantity", "set-value", "80");
        app.act("erp/dialog/create", "click");
        assert_eq!(
            find_by_id(&app.state(), "orders", "PO-1043")["status"],
            "pending"
        );
    }

    #[test]
    fn invalid_dialog_quantity_keeps_dialog_open_with_error() {
        let mut app = TestApp::new::<ErpApp>(7);
        app.act("erp/nav/purchasing", "click");
        app.act("erp/orders/new", "click");
        app.act_with("erp/dialog/quantity", "set-value", "0");
        app.act("erp/dialog/create", "click");
        app.expect_state(r#"dialog != null"#);
        app.expect_state(r#"dialog.error != null"#);
        assert!(app.state()["orders"]
            .as_array()
            .unwrap()
            .iter()
            .all(|order| order["id"] != "PO-1042"));
    }

    #[test]
    fn approve_reject_pay_and_intents_work() {
        let mut app = TestApp::new::<ErpApp>(7);
        app.act("erp/nav/purchasing", "click");
        app.act("erp/orders/row/PO-1041", "click");
        app.act("erp/orders/approve/PO-1041", "click");
        assert_eq!(
            find_by_id(&app.state(), "orders", "PO-1041")["status"],
            "approved"
        );
        app.act("erp/orders/row/PO-1039", "click");
        app.act("erp/orders/reject/PO-1039", "click");
        assert_eq!(
            find_by_id(&app.state(), "orders", "PO-1039")["status"],
            "rejected"
        );
        app.act("erp/nav/invoices", "click");
        app.act("erp/invoices/row/INV-2040", "click");
        app.act("erp/invoices/pay/INV-2040", "click");
        assert_eq!(
            find_by_id(&app.state(), "invoices", "INV-2040")["status"],
            "paid"
        );

        let created = app.invoke(
            "erp_create_order",
            serde_json::json!({
                "supplier_id": "sup-atlas",
                "item_id": "SKU-1001",
                "quantity": 120
            }),
        );
        assert_eq!(created["status"], "pending");
        app.invoke(
            "erp_approve_order",
            serde_json::json!({ "id": created["id"] }),
        );
        app.invoke(
            "erp_receive_order",
            serde_json::json!({ "id": created["id"] }),
        );
        assert_eq!(
            find_by_id(&app.state(), "inventory", "SKU-1001")["on_hand"],
            162
        );
    }

    #[test]
    fn stock_cannot_go_negative() {
        let mut app = TestApp::new::<ErpApp>(7);
        let err = app
            .try_invoke(
                "erp_adjust_stock",
                serde_json::json!({ "item_id": "SKU-1003", "delta": -100 }),
            )
            .unwrap_err();
        assert_eq!(err.code, "validation/invalid");
        assert_eq!(
            find_by_id(&app.state(), "inventory", "SKU-1003")["on_hand"],
            18
        );
    }

    #[test]
    fn overview_page_scrolls_when_viewport_is_short() {
        use trel_render_wgpu::{
            InputEvent, InputState, LayoutEngine, Point, Size, TextEngine, WgpuTheme,
        };

        let tree = ErpApp::seeded().view();
        let theme = WgpuTheme::light();
        let mut text = TextEngine::new();
        let mut engine = LayoutEngine::new();
        let viewport = Size::new(1100.0, 620.0);
        let layout = engine.layout(&tree, &theme, &mut text, viewport);
        let rect = layout
            .boxes
            .get("erp/scroll/overview")
            .expect("overview scroll container")
            .rect;
        let mut input = InputState::new();
        let events = input.handle_event(
            InputEvent::Scroll {
                position: Point::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
                delta_x: 0.0,
                delta_y: 160.0,
            },
            &tree,
            &layout,
            &theme,
            &mut text,
        );
        assert!(events.is_empty());
        let offset = input.scroll_offset("erp/scroll/overview");
        assert!(
            offset.y > 0.0,
            "overview should scroll when content exceeds viewport: offset={offset:?}, rect={rect:?}"
        );
    }

    #[test]
    fn checkpoint_restores_erp_state() {
        let mut app = TestApp::new::<ErpApp>(7);
        let checkpoint = app.session().export_checkpoint();
        app.act("erp/nav/invoices", "click");
        app.act("erp/invoices/row/INV-2040", "click");
        app.act("erp/invoices/pay/INV-2040", "click");
        assert_eq!(
            find_by_id(&app.state(), "invoices", "INV-2040")["status"],
            "paid"
        );
        let restored: Session<ErpApp> = Session::from_checkpoint_with_principal(
            checkpoint,
            Actor::test(),
            Principal::admin(),
            |_cx| ErpApp::seeded(),
        )
        .unwrap();
        assert_eq!(restored.state()["section"], "overview");
        assert_eq!(
            find_by_id(&restored.state(), "invoices", "INV-2040")["status"],
            "overdue"
        );
    }
}
