use trel::prelude::*;

use crate::{
    money, AuditEntry, ErpApp, InventoryFilter, InventoryItem, Invoice, InvoiceFilter,
    InvoiceStatus, NewOrderDialog, OrderFilter, OrderStatus, PurchaseOrder, Section, Supplier,
    SupplierStatus,
};

fn px(value: f32) -> Dimension {
    Dimension::px(value)
}

fn token(name: &str) -> ColorRef {
    ColorRef::token(name)
}

fn clear_border() -> Border {
    Border::all(0.0, token("border.default").with_alpha(0.0))
}

fn bottom_border() -> Border {
    let mut border = Border::all(1.0, token("border.default"));
    border.sides = Some(BorderSides {
        top: false,
        right: false,
        bottom: true,
        left: false,
    });
    border
}

fn plain_box() -> NodeStyle {
    NodeStyle::new()
        .background(token("surface.canvas").with_alpha(0.0))
        .border(clear_border())
        .padding(Edges::all(px(0.0)))
        .gap(px(0.0))
}

fn row(id: &str, gap: f32, children: Vec<Node>) -> Node {
    Node::new(id, Role::Row, "")
        .style(plain_box().gap(px(gap)).align(Align::Center))
        .children(children)
}

fn stretch_row(id: &str, gap: f32, children: Vec<Node>) -> Node {
    Node::new(id, Role::Row, "")
        .style(
            plain_box()
                .gap(px(gap))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Stretch),
        )
        .children(children)
}

fn text_node(
    id: impl Into<String>,
    label: impl Into<String>,
    size: f32,
    weight: u16,
    color: &str,
) -> Node {
    Node::new(id, Role::Text, label).style(NodeStyle::new().foreground(token(color)).text(
        TextStyle {
            font_size: Some(FontSize::Px(size)),
            font_weight: Some(weight),
            line_height: Some(LineHeight::Multiple(1.35)),
            color: Some(token(color)),
            ..TextStyle::default()
        },
    ))
}

fn panel_card(id: &str, title: &str, style: NodeStyle, body: Vec<Node>) -> Node {
    Node::new(id, Role::Card, title).style(style).child(
        Node::new(format!("{id}/body"), Role::Stack, "")
            .description("stretch")
            .style(NodeStyle::new().gap(px(10.0)).margin(Edges {
                top: Some(px(24.0)),
                right: None,
                bottom: None,
                left: None,
            }))
            .children(body),
    )
}

fn detail_row(id: &str, label: &str, value: impl Into<String>) -> Node {
    row(
        id,
        8.0,
        vec![
            text_node(format!("{id}/label"), label, 12.5, 400, "text.secondary"),
            Node::new(format!("{id}/spacer"), Role::Spacer, ""),
            text_node(
                format!("{id}/value"),
                value.into(),
                13.0,
                500,
                "text.primary",
            ),
        ],
    )
    .style(
        plain_box()
            .gap(px(8.0))
            .with_width(Dimension::Percent(100.0))
            .align(Align::Center),
    )
}

fn stat_card(id: &str, label: &str, value: &str, description: &str) -> Node {
    Node::new(id, Role::Statistic, label)
        .value(value)
        .description(description)
        .style(
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(170.0))
                .with_height(px(104.0)),
        )
}

fn progress_row(id: &str, label: &str, value: &str) -> Node {
    Node::new(id, Role::Progress, label).value(value).style(
        NodeStyle::new()
            .with_width(Dimension::Percent(100.0))
            .min_height(px(38.0)),
    )
}

fn cell(id: String, value: impl Into<String>) -> Node {
    Node::new(id, Role::Cell, "").value(value.into())
}

impl ErpApp {
    pub(crate) fn build_tree(&self) -> SemanticTree {
        let body = Node::new("erp/body", Role::Row, "ERP body")
            .style(
                plain_box()
                    .gap(px(0.0))
                    .with_width(Dimension::Percent(100.0))
                    .flex_1(true)
                    .min_width(px(0.0))
                    .min_height(px(0.0))
                    .align(Align::Stretch),
            )
            .child(self.sidebar())
            .child(self.main_content());

        let appbar = Node::new("erp/appbar", Role::AppBar, "Atlas ERP")
            .style(
                plain_box()
                    .background(token("surface.raised"))
                    .foreground(token("text.primary"))
                    .border(bottom_border())
                    .radius(0.0)
                    .padding(Edges::xy(px(18.0), px(10.0)))
                    .gap(px(10.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            )
            .children(vec![
                Node::new("erp/appbar/spacer", Role::Spacer, ""),
                Node::new("erp/appbar/pending", Role::Status, self.header_status())
                    .style(NodeStyle::new().foreground(token("text.tertiary"))),
                Node::new("erp/appbar/activity", Role::IconButton, "Audit activity")
                    .value("file-text")
                    .variant("ghost")
                    .action(Action::Click),
                Node::new("erp/appbar/settings", Role::IconButton, "Settings")
                    .value("settings")
                    .variant("ghost")
                    .action(Action::Click),
                Node::new("erp/appbar/avatar", Role::Avatar, "Avery Patel")
                    .description("md online"),
            ]);

        let scaffold = Node::new("erp/scaffold", Role::Scaffold, "Atlas ERP")
            .style(
                plain_box()
                    .background(token("surface.canvas"))
                    .border(clear_border())
                    .gap(px(0.0))
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(appbar)
            .child(body);

        let mut window = Node::new("erp/window", Role::Window, "Atlas ERP — Trel native ERP")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .child(scaffold);
        if let Some(dialog) = &self.dialog {
            window = window.child(self.new_order_dialog(dialog));
        }
        SemanticTree::new(window)
    }

    fn header_status(&self) -> String {
        let pending = self.pending_orders().len();
        let low = self.low_stock_items().len();
        format!("{pending} pending approvals · {low} low stock")
    }

    fn sidebar(&self) -> Node {
        let pending = self.pending_orders().len();
        let low = self.low_stock_items().len();
        let overdue = self
            .invoices
            .iter()
            .filter(|invoice| invoice.status == InvoiceStatus::Overdue)
            .count();
        let active_suppliers = self
            .suppliers
            .iter()
            .filter(|supplier| supplier.status == SupplierStatus::Active)
            .count();

        let nav_items: Vec<Node> = Section::ALL
            .iter()
            .map(|section| {
                let selected = *section == self.section;
                let description = match section {
                    Section::Overview => "Command center".to_string(),
                    Section::Purchasing => {
                        if pending == 0 {
                            "All clear".to_string()
                        } else {
                            format!("{pending} pending")
                        }
                    }
                    Section::Inventory => {
                        if low == 0 {
                            "Healthy".to_string()
                        } else {
                            format!("{low} low stock")
                        }
                    }
                    Section::Invoices => {
                        if overdue == 0 {
                            "On track".to_string()
                        } else {
                            format!("{overdue} overdue")
                        }
                    }
                    Section::Suppliers => format!("{active_suppliers} active"),
                    Section::Activity => "Audit trail".to_string(),
                    Section::Settings => "Rules".to_string(),
                };
                Node::new(
                    format!("erp/nav/{}", section.key()),
                    Role::ListItem,
                    section.label(),
                )
                .description(description)
                .selected(selected)
                .action(Action::Click)
                .style(
                    NodeStyle::new()
                        .foreground(token("sidebar.fg"))
                        .background(if selected {
                            token("surface.selected")
                        } else {
                            token("surface.canvas").with_alpha(0.0)
                        })
                        .border(clear_border())
                        .padding(Edges::xy(px(10.0), px(6.0)))
                        .gap(px(1.0))
                        .with_width(Dimension::Percent(100.0)),
                )
            })
            .collect();

        let healthy = self.inventory.len().saturating_sub(low);
        let health_pct = if self.inventory.is_empty() {
            100
        } else {
            (healthy * 100 / self.inventory.len()) as u32
        };

        let brand = Node::new("erp/sidebar/brand", Role::Row, "")
            .style(
                plain_box()
                    .gap(px(10.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            )
            .children(vec![
                Node::new("erp/sidebar/avatar", Role::Avatar, "Atlas Manufacturing")
                    .description("md"),
                Node::new("erp/sidebar/brand-text", Role::Stack, "")
                    .description("stretch")
                    .style(
                        NodeStyle::new()
                            .gap(px(1.0))
                            .flex_1(true)
                            .min_width(px(0.0)),
                    )
                    .children(vec![
                        text_node(
                            "erp/sidebar/brand-name",
                            "Atlas Manufacturing",
                            14.0,
                            600,
                            "sidebar.fg",
                        ),
                        text_node(
                            "erp/sidebar/brand-plan",
                            "ERP workspace · FY27",
                            11.5,
                            400,
                            "text.tertiary",
                        ),
                    ]),
            ]);

        let snapshot_card = Node::new("erp/sidebar/snapshot", Role::Stack, "")
            .description("stretch")
            .style(
                NodeStyle::new()
                    .background(token("surface.subtle"))
                    .border(Border::all(1.0, token("border.default")))
                    .radius(10.0)
                    .padding(Edges::all(px(12.0)))
                    .gap(px(8.0)),
            )
            .children(vec![
                text_node(
                    "erp/sidebar/snapshot-title",
                    "Inventory health",
                    12.0,
                    500,
                    "sidebar.fg",
                ),
                progress_row(
                    "erp/sidebar/health",
                    "Healthy SKUs",
                    &health_pct.to_string(),
                ),
                text_node(
                    "erp/sidebar/snapshot-caption",
                    format!(
                        "{healthy} of {} SKUs above reorder level · {}",
                        self.inventory.len(),
                        money(self.inventory_value_cents())
                    ),
                    11.0,
                    400,
                    "text.tertiary",
                ),
            ]);

        Node::new("erp/sidebar", Role::NavigationDrawer, "Operations")
            .style(
                plain_box()
                    .background(token("sidebar.bg"))
                    .foreground(token("sidebar.fg"))
                    .border(Border::all(1.0, token("sidebar.border")))
                    .radius(0.0)
                    .padding(Edges::all(px(14.0)))
                    .gap(px(9.0))
                    .with_width(px(236.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .children(vec![
                brand,
                Node::new("erp/sidebar/sep", Role::Separator, ""),
                Node::new("erp/sidebar/nav", Role::List, "ERP navigation")
                    .style(
                        NodeStyle::new()
                            .gap(px(2.0))
                            .with_width(Dimension::Percent(100.0)),
                    )
                    .children(nav_items),
                Node::new("erp/sidebar/sep2", Role::Separator, ""),
                snapshot_card,
                Node::new("erp/sidebar/spacer", Role::Spacer, ""),
                Node::new("erp/sidebar/status", Role::Status, "Deterministic session")
                    .style(NodeStyle::new().foreground(token("text.tertiary"))),
            ])
    }

    fn main_content(&self) -> Node {
        let content = match self.section {
            Section::Overview => self.overview_page(),
            Section::Purchasing => self.purchasing_page(),
            Section::Inventory => self.inventory_page(),
            Section::Invoices => self.invoices_page(),
            Section::Suppliers => self.suppliers_page(),
            Section::Activity => self.activity_page(),
            Section::Settings => self.settings_page(),
        };

        let content_scroll = Node::new(
            format!("erp/scroll/{}", self.section.key()),
            Role::Scroll,
            "Page content",
        )
        .style(
            plain_box()
                .gap(px(0.0))
                .padding(Edges::all(px(0.0)))
                .flex_1(true)
                .min_width(px(0.0))
                .min_height(px(0.0))
                .with_width(Dimension::Percent(100.0)),
        )
        .child(content);

        Node::new("erp/main", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .background(token("surface.canvas"))
                    .gap(px(14.0))
                    .padding(Edges::all(px(20.0)))
                    .flex_1(true)
                    .min_width(px(0.0))
                    .min_height(px(0.0))
                    .with_height(Dimension::Percent(100.0)),
            )
            .children(vec![self.page_header(), content_scroll])
    }

    fn page_header(&self) -> Node {
        let title = Node::new("erp/header/title", Role::Heading, self.section.label()).style(
            NodeStyle::new()
                .foreground(token("text.primary"))
                .text(TextStyle {
                    font_size: Some(FontSize::Px(24.0)),
                    font_weight: Some(600),
                    line_height: Some(LineHeight::Multiple(1.2)),
                    letter_spacing: Some(-0.4),
                    ..TextStyle::default()
                }),
        );
        let subtitle = text_node(
            "erp/header/subtitle",
            self.section.subtitle(),
            13.0,
            400,
            "text.secondary",
        );
        let titles = Node::new("erp/header/titles", Role::Stack, "")
            .description("stretch")
            .style(
                NodeStyle::new()
                    .gap(px(3.0))
                    .flex_1(true)
                    .min_width(px(0.0))
                    .min_height(px(0.0)),
            )
            .children(vec![title, subtitle]);

        let controls = match self.section {
            Section::Overview => row(
                "erp/header/controls",
                8.0,
                vec![
                    Node::new("erp/overview/view-stock", Role::Button, "View inventory")
                        .variant("outline")
                        .action(Action::Click),
                    Node::new(
                        "erp/overview/review-orders",
                        Role::Button,
                        "Review approvals",
                    )
                    .action(Action::Click),
                ],
            ),
            Section::Purchasing => row(
                "erp/header/controls",
                8.0,
                vec![Node::new("erp/orders/new", Role::Button, "New order").action(Action::Click)],
            ),
            Section::Inventory => row(
                "erp/header/controls",
                8.0,
                vec![Node::new(
                    "erp/header/low-stock",
                    Role::Status,
                    format!("{} low stock items", self.low_stock_items().len()),
                )
                .style(NodeStyle::new().foreground(token("text.secondary")))],
            ),
            Section::Invoices => row(
                "erp/header/controls",
                8.0,
                vec![Node::new(
                    "erp/header/overdue",
                    Role::Status,
                    format!(
                        "{} overdue",
                        self.invoices
                            .iter()
                            .filter(|invoice| invoice.status == InvoiceStatus::Overdue)
                            .count()
                    ),
                )
                .style(NodeStyle::new().foreground(token("accent-dot")))],
            ),
            Section::Suppliers => row(
                "erp/header/controls",
                8.0,
                vec![Node::new(
                    "erp/suppliers/new-order",
                    Role::Button,
                    "New purchase order",
                )
                .action(Action::Click)],
            ),
            Section::Activity => row(
                "erp/header/controls",
                8.0,
                vec![Node::new(
                    "erp/header/audit-count",
                    Role::Status,
                    format!("{} audit events", self.audit.len()),
                )
                .style(NodeStyle::new().foreground(token("text.secondary")))],
            ),
            Section::Settings => row(
                "erp/header/controls",
                8.0,
                vec![Node::new(
                    "erp/header/save-state",
                    Role::Status,
                    "Changes apply immediately",
                )
                .style(NodeStyle::new().foreground(token("text.secondary")))],
            ),
        };

        Node::new("erp/header", Role::Row, "")
            .style(
                plain_box()
                    .background(token("surface.canvas").with_alpha(0.0))
                    .border(clear_border())
                    .gap(px(12.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            )
            .children(vec![titles, controls])
    }

    fn overview_page(&self) -> Node {
        let pending = self.pending_orders().len();
        let low = self.low_stock_items().len();
        let overdue = self
            .invoices
            .iter()
            .filter(|invoice| invoice.status == InvoiceStatus::Overdue)
            .count();

        let kpis = stretch_row(
            "erp/overview/kpis",
            16.0,
            vec![
                stat_card(
                    "erp/kpi/inventory-value",
                    "Inventory value",
                    &money(self.inventory_value_cents()),
                    "Across 3 warehouses",
                ),
                stat_card(
                    "erp/kpi/low-stock",
                    "Low stock items",
                    &low.to_string(),
                    if low == 0 {
                        "All SKUs healthy"
                    } else {
                        "Needs replenishment"
                    },
                ),
                stat_card(
                    "erp/kpi/pending-orders",
                    "Open purchase orders",
                    &(pending
                        + self
                            .orders
                            .iter()
                            .filter(|order| order.status == OrderStatus::Approved)
                            .count())
                    .to_string(),
                    &format!("{pending} awaiting approval"),
                ),
                stat_card(
                    "erp/kpi/receivables",
                    "Outstanding invoices",
                    &money(self.invoice_outstanding_total()),
                    &format!("{overdue} overdue"),
                ),
            ],
        );

        let (warehouse_csv, warehouse_desc) = self.warehouse_chart();
        let (spend_csv, spend_desc, spend_values) = self.supplier_spend_chart();

        let warehouse_card = panel_card(
            "erp/overview/warehouse-card",
            "Inventory value by warehouse",
            NodeStyle::new()
                .grow(2.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(310.0)),
            vec![Node::new("erp/overview/warehouse-chart", Role::Chart, "")
                .value(warehouse_csv)
                .description(format!("bar {warehouse_desc}"))
                .variant("plain")
                .style(
                    NodeStyle::new()
                        .with_width(Dimension::Percent(100.0))
                        .with_height(px(110.0))
                        .padding(Edges::all(px(0.0))),
                )],
        );

        let spend_legend: Vec<Node> = spend_values
            .iter()
            .enumerate()
            .map(|(index, (name, cents))| {
                legend_row(
                    &format!("erp/overview/spend-{index}"),
                    name,
                    &money(*cents),
                    "text.secondary",
                )
            })
            .collect();
        let spend_card = panel_card(
            "erp/overview/spend-card",
            "Purchase spend by supplier",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(310.0)),
            vec![
                Node::new("erp/overview/spend-chart", Role::Chart, "")
                    .value(spend_csv)
                    .description(format!("donut {spend_desc}"))
                    .variant("plain")
                    .style(
                        NodeStyle::new()
                            .with_width(Dimension::Percent(100.0))
                            .with_height(px(110.0))
                            .padding(Edges::all(px(0.0))),
                    ),
                Node::new("erp/overview/spend-list", Role::Stack, "")
                    .description("stretch")
                    .style(NodeStyle::new().gap(px(5.0)))
                    .children(spend_legend),
            ],
        );

        let charts = stretch_row(
            "erp/overview/charts",
            16.0,
            vec![warehouse_card, spend_card],
        );

        let pending_orders = self.pending_orders();
        let queue_body = if pending_orders.is_empty() {
            vec![empty_state(
                "erp/overview/queue-empty",
                "No approvals waiting",
                "New orders at or above the threshold appear here.",
            )]
        } else {
            vec![self.orders_table(&pending_orders, "erp/overview/queue")]
        };
        let queue_card = panel_card(
            "erp/overview/queue-card",
            "Approval queue",
            NodeStyle::new()
                .grow(2.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(300.0)),
            queue_body,
        );

        let low_items = self.low_stock_items();
        let watch_body = if low_items.is_empty() {
            vec![empty_state(
                "erp/overview/watch-empty",
                "Stock levels healthy",
                "No SKUs are below their reorder point.",
            )]
        } else {
            vec![
                Node::new("erp/overview/watch-list", Role::List, "Low stock watchlist")
                    .style(
                        NodeStyle::new()
                            .gap(px(2.0))
                            .with_width(Dimension::Percent(100.0)),
                    )
                    .children(
                        low_items
                            .iter()
                            .map(|item| {
                                Node::new(
                                    format!("erp/overview/watch/{}", item.id),
                                    Role::ListItem,
                                    format!("{} · {}", item.id, item.name),
                                )
                                .description(format!(
                                    "{} on hand · reorder at {} · {}",
                                    item.on_hand, item.reorder_level, item.warehouse
                                ))
                                .style(
                                    NodeStyle::new()
                                        .padding(Edges::xy(px(8.0), px(6.0)))
                                        .with_width(Dimension::Percent(100.0)),
                                )
                            })
                            .collect::<Vec<_>>(),
                    ),
            ]
        };
        let watch_card = panel_card(
            "erp/overview/watch-card",
            "Low stock watchlist",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(300.0)),
            watch_body,
        );

        let bottom = stretch_row("erp/overview/bottom", 16.0, vec![queue_card, watch_card]);

        Node::new("erp/page/overview", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .gap(px(14.0))
                    .min_width(px(0.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .children(vec![kpis, charts, bottom])
    }

    fn invoice_outstanding_total(&self) -> u64 {
        self.outstanding_invoice_cents()
    }

    fn purchasing_page(&self) -> Node {
        let filters = Node::new("erp/orders/filters", Role::SegmentedButton, "Order status")
            .children(
                OrderFilter::ALL
                    .iter()
                    .map(|filter| {
                        Node::new(
                            format!("erp/orders/filter/{}", filter.key()),
                            Role::Button,
                            filter.label(),
                        )
                        .selected(*filter == self.order_filter)
                        .action(Action::Click)
                    })
                    .collect::<Vec<_>>(),
            );
        let toolbar = row(
            "erp/orders/toolbar",
            10.0,
            vec![
                Node::new("erp/orders/search", Role::Search, "Search orders")
                    .description("Order, supplier, item or status")
                    .value(self.order_search.clone())
                    .action(Action::SetText)
                    .style(NodeStyle::new().with_width(px(320.0)).min_width(px(180.0))),
                filters,
                Node::new("erp/orders/toolbar/spacer", Role::Spacer, ""),
                Node::new(
                    "erp/orders/count",
                    Role::Status,
                    format!("{} orders", self.filtered_orders().len()),
                )
                .style(NodeStyle::new().foreground(token("text.secondary"))),
            ],
        )
        .style(
            plain_box()
                .gap(px(10.0))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center),
        );

        let visible = self.filtered_orders();
        let table_body = if visible.is_empty() {
            vec![empty_state(
                "erp/orders/empty",
                "No purchase orders match",
                "Try another status filter or search term.",
            )]
        } else {
            vec![self.orders_table(&visible, "erp/orders")]
        };
        let orders_card = panel_card(
            "erp/orders/card",
            "Purchase orders",
            NodeStyle::new()
                .grow(2.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(520.0)),
            table_body,
        );
        let detail_card = panel_card(
            "erp/orders/detail",
            "Order details",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(520.0)),
            vec![self.order_detail()],
        );
        let split = stretch_row("erp/orders/split", 16.0, vec![orders_card, detail_card]);

        Node::new("erp/page/purchasing", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .gap(px(14.0))
                    .min_width(px(0.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .children(vec![toolbar, split])
    }

    fn order_detail(&self) -> Node {
        let Some(order) = self.selected_order.as_deref().and_then(|id| self.order(id)) else {
            return empty_state(
                "erp/orders/detail-empty",
                "No order selected",
                "Click a row in the purchase order table to view details.",
            );
        };
        let supplier = self
            .supplier(&order.supplier_id)
            .map(|supplier| supplier.name.as_str())
            .unwrap_or(order.supplier_id.as_str());
        let item = self
            .item(&order.item_id)
            .map(|item| format!("{} · {}", item.id, item.name))
            .unwrap_or_else(|| order.item_id.clone());
        let mut children = vec![
            detail_row("erp/orders/detail/id", "Order", order.id.clone()),
            detail_row("erp/orders/detail/supplier", "Supplier", supplier),
            detail_row("erp/orders/detail/item", "Item", item),
            detail_row(
                "erp/orders/detail/qty",
                "Quantity",
                format!("{} units", order.quantity),
            ),
            detail_row(
                "erp/orders/detail/cost",
                "Unit cost",
                money(u64::from(order.unit_cost_cents)),
            ),
            detail_row("erp/orders/detail/total", "Total", money(self.total(order))),
            detail_row(
                "erp/orders/detail/created",
                "Created",
                order.created.clone(),
            ),
            row(
                "erp/orders/detail/status-row",
                8.0,
                vec![
                    text_node(
                        "erp/orders/detail/status-label",
                        "Status",
                        12.5,
                        400,
                        "text.secondary",
                    ),
                    Node::new("erp/orders/detail/status-spacer", Role::Spacer, ""),
                    Node::new(
                        "erp/orders/detail/status",
                        Role::Badge,
                        order.status.label(),
                    ),
                ],
            )
            .style(
                plain_box()
                    .gap(px(8.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            ),
        ];
        let mut actions = Vec::new();
        match order.status {
            OrderStatus::Pending => {
                actions.push(
                    Node::new(
                        format!("erp/orders/approve/{}", order.id),
                        Role::Button,
                        "Approve",
                    )
                    .action(Action::Click),
                );
                actions.push(
                    Node::new(
                        format!("erp/orders/reject/{}", order.id),
                        Role::Button,
                        "Reject",
                    )
                    .variant("outline")
                    .action(Action::Click),
                );
            }
            OrderStatus::Approved => {
                actions.push(
                    Node::new(
                        format!("erp/orders/receive/{}", order.id),
                        Role::Button,
                        "Receive stock",
                    )
                    .action(Action::Click),
                );
            }
            _ => {
                actions.push(text_node(
                    format!("erp/orders/detail/note-{}", order.id),
                    if order.status == OrderStatus::Received {
                        "Stock has been added to the target warehouse."
                    } else if order.status == OrderStatus::Rejected {
                        "This order was rejected and cannot be received."
                    } else {
                        "Draft orders are not yet submitted."
                    },
                    12.5,
                    400,
                    "text.secondary",
                ));
            }
        }
        actions.push(
            Node::new("erp/orders/detail-close", Role::Button, "Close")
                .variant("outline")
                .description("small")
                .action(Action::Click),
        );
        children.push(
            row("erp/orders/detail/actions", 8.0, actions).style(
                plain_box()
                    .gap(px(8.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            ),
        );
        Node::new("erp/orders/detail-body", Role::Stack, "")
            .description("stretch")
            .style(NodeStyle::new().gap(px(10.0)))
            .children(children)
    }

    fn orders_table(&self, orders: &[&PurchaseOrder], prefix: &str) -> Node {
        let mut children = vec![
            Node::new(
                format!("{prefix}/header/order"),
                Role::ColumnHeader,
                "Order",
            ),
            Node::new(
                format!("{prefix}/header/supplier"),
                Role::ColumnHeader,
                "Supplier",
            ),
            Node::new(format!("{prefix}/header/item"), Role::ColumnHeader, "Item"),
            Node::new(
                format!("{prefix}/header/total"),
                Role::ColumnHeader,
                "Total",
            )
            .variant("end"),
            Node::new(
                format!("{prefix}/header/status"),
                Role::ColumnHeader,
                "Status",
            ),
        ];
        for order in orders {
            let id = format!("{prefix}/row-data/{}", order.id);
            let supplier = self
                .supplier(&order.supplier_id)
                .map(|supplier| {
                    supplier
                        .name
                        .split_whitespace()
                        .next()
                        .unwrap_or(supplier.name.as_str())
                        .to_string()
                })
                .unwrap_or_else(|| order.supplier_id.clone());
            children.push(
                Node::new(format!("erp/orders/row/{}", order.id), Role::Row, "")
                    .selected(self.selected_order.as_deref() == Some(order.id.as_str()))
                    .action(Action::Click)
                    .children(vec![
                        cell(format!("{id}/order"), order.id.clone()),
                        cell(format!("{id}/supplier"), supplier),
                        cell(format!("{id}/item"), order.item_id.clone()),
                        cell(format!("{id}/total"), money(self.total(order))),
                        cell(format!("{id}/status"), order.status.label()),
                    ]),
            );
        }
        Node::new(format!("{prefix}/table"), Role::Table, "Purchase orders")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .border(clear_border()),
            )
            .children(children)
    }

    fn inventory_page(&self) -> Node {
        let filters = Node::new(
            "erp/inventory/filters",
            Role::SegmentedButton,
            "Stock filter",
        )
        .children(
            InventoryFilter::ALL
                .iter()
                .map(|filter| {
                    Node::new(
                        format!("erp/inventory/filter/{}", filter.key()),
                        Role::Button,
                        filter.label(),
                    )
                    .selected(*filter == self.inventory_filter)
                    .action(Action::Click)
                })
                .collect::<Vec<_>>(),
        );
        let toolbar = row(
            "erp/inventory/toolbar",
            10.0,
            vec![
                Node::new("erp/inventory/search", Role::Search, "Search inventory")
                    .description("SKU, item, category or warehouse")
                    .value(self.inventory_search.clone())
                    .action(Action::SetText)
                    .style(NodeStyle::new().with_width(px(320.0)).min_width(px(180.0))),
                filters,
                Node::new("erp/inventory/toolbar/spacer", Role::Spacer, ""),
                Node::new(
                    "erp/inventory/count",
                    Role::Status,
                    format!("{} SKUs", self.filtered_inventory().len()),
                )
                .style(NodeStyle::new().foreground(token("text.secondary"))),
            ],
        )
        .style(
            plain_box()
                .gap(px(10.0))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center),
        );

        let visible = self.filtered_inventory();
        let table_body = if visible.is_empty() {
            vec![empty_state(
                "erp/inventory/empty",
                "No inventory items match",
                "Try another stock filter or search term.",
            )]
        } else {
            vec![self.inventory_table(&visible, "erp/inventory")]
        };
        let table_card = panel_card(
            "erp/inventory/card",
            "Inventory",
            NodeStyle::new()
                .grow(2.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(520.0)),
            table_body,
        );
        let detail_card = panel_card(
            "erp/inventory/detail",
            "Item details",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(520.0)),
            vec![self.inventory_detail()],
        );
        let split = stretch_row("erp/inventory/split", 16.0, vec![table_card, detail_card]);

        Node::new("erp/page/inventory", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .gap(px(14.0))
                    .min_width(px(0.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .children(vec![toolbar, split])
    }

    fn inventory_table(&self, items: &[&InventoryItem], prefix: &str) -> Node {
        let mut children = vec![
            Node::new(format!("{prefix}/header/sku"), Role::ColumnHeader, "SKU"),
            Node::new(format!("{prefix}/header/item"), Role::ColumnHeader, "Item"),
            Node::new(
                format!("{prefix}/header/on-hand"),
                Role::ColumnHeader,
                "On hand",
            )
            .variant("end"),
            Node::new(
                format!("{prefix}/header/status"),
                Role::ColumnHeader,
                "Status",
            ),
        ];
        for item in items {
            let id = format!("{prefix}/row-data/{}", item.id);
            children.push(
                Node::new(format!("erp/inventory/row/{}", item.id), Role::Row, "")
                    .selected(self.selected_item.as_deref() == Some(item.id.as_str()))
                    .action(Action::Click)
                    .children(vec![
                        cell(format!("{id}/sku"), item.id.clone()),
                        cell(format!("{id}/name"), item.name.clone()),
                        cell(format!("{id}/on-hand"), item.on_hand.to_string()),
                        cell(
                            format!("{id}/status"),
                            if item.is_low_stock() { "Low" } else { "OK" },
                        ),
                    ]),
            );
        }
        Node::new(format!("{prefix}/table"), Role::Table, "Inventory items")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .border(clear_border()),
            )
            .children(children)
    }

    fn inventory_detail(&self) -> Node {
        let Some(item) = self.selected_item.as_deref().and_then(|id| self.item(id)) else {
            return empty_state(
                "erp/inventory/detail-empty",
                "No item selected",
                "Click a row in the inventory table to inspect stock levels.",
            );
        };
        let pct = item
            .on_hand
            .saturating_mul(100)
            .checked_div(item.reorder_level)
            .map(|value| value.min(100))
            .unwrap_or(100);
        let mut children = vec![
            detail_row("erp/inventory/detail/sku", "SKU", item.id.clone()),
            detail_row("erp/inventory/detail/name", "Item", item.name.clone()),
            detail_row(
                "erp/inventory/detail/category",
                "Category",
                item.category.clone(),
            ),
            detail_row(
                "erp/inventory/detail/warehouse",
                "Warehouse",
                item.warehouse.clone(),
            ),
            detail_row(
                "erp/inventory/detail/on-hand",
                "On hand",
                format!("{} units", item.on_hand),
            ),
            detail_row(
                "erp/inventory/detail/reorder",
                "Reorder at",
                format!("{} units", item.reorder_level),
            ),
            detail_row(
                "erp/inventory/detail/value",
                "Stock value",
                money(u64::from(item.on_hand) * u64::from(item.unit_cost_cents)),
            ),
            progress_row(
                "erp/inventory/detail/level",
                if item.is_low_stock() {
                    "Below reorder level"
                } else {
                    "Stock level"
                },
                &pct.to_string(),
            ),
        ];
        let mut actions = vec![
            Node::new(
                format!("erp/inventory/increase/{}", item.id),
                Role::Button,
                "+10",
            )
            .variant("outline")
            .description("small")
            .action(Action::Click),
            Node::new(
                format!("erp/inventory/decrease/{}", item.id),
                Role::Button,
                "-10",
            )
            .variant("outline")
            .description("small")
            .enabled(item.on_hand > 0)
            .action(Action::Click),
            Node::new(
                format!("erp/inventory/restock/{}", item.id),
                Role::Button,
                "Restock",
            )
            .description("small")
            .action(Action::Click),
        ];
        actions.shrink_to_fit();
        children.push(
            row("erp/inventory/detail/actions", 8.0, actions).style(
                plain_box()
                    .gap(px(8.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            ),
        );
        Node::new("erp/inventory/detail-body", Role::Stack, "")
            .description("stretch")
            .style(NodeStyle::new().gap(px(10.0)))
            .children(children)
    }

    fn invoices_page(&self) -> Node {
        let filters = Node::new(
            "erp/invoices/filters",
            Role::SegmentedButton,
            "Invoice filter",
        )
        .children(
            InvoiceFilter::ALL
                .iter()
                .map(|filter| {
                    Node::new(
                        format!("erp/invoices/filter/{}", filter.key()),
                        Role::Button,
                        filter.label(),
                    )
                    .selected(*filter == self.invoice_filter)
                    .action(Action::Click)
                })
                .collect::<Vec<_>>(),
        );
        let toolbar = row(
            "erp/invoices/toolbar",
            10.0,
            vec![
                Node::new("erp/invoices/search", Role::Search, "Search invoices")
                    .description("Invoice, customer, order or status")
                    .value(self.invoice_search.clone())
                    .action(Action::SetText)
                    .style(NodeStyle::new().with_width(px(320.0)).min_width(px(180.0))),
                filters,
                Node::new("erp/invoices/toolbar/spacer", Role::Spacer, ""),
                Node::new(
                    "erp/invoices/count",
                    Role::Status,
                    format!("{} invoices", self.filtered_invoices().len()),
                )
                .style(NodeStyle::new().foreground(token("text.secondary"))),
            ],
        )
        .style(
            plain_box()
                .gap(px(10.0))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center),
        );

        let visible = self.filtered_invoices();
        let table_body = if visible.is_empty() {
            vec![empty_state(
                "erp/invoices/empty",
                "No invoices match",
                "Try another status filter or search term.",
            )]
        } else {
            vec![self.invoices_table(&visible, "erp/invoices")]
        };
        let table_card = panel_card(
            "erp/invoices/card",
            "Customer invoices",
            NodeStyle::new()
                .grow(2.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(520.0)),
            table_body,
        );
        let detail_card = panel_card(
            "erp/invoices/detail",
            "Invoice details",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(520.0)),
            vec![self.invoice_detail()],
        );
        let split = stretch_row("erp/invoices/split", 16.0, vec![table_card, detail_card]);

        Node::new("erp/page/invoices", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .gap(px(14.0))
                    .min_width(px(0.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .children(vec![toolbar, split])
    }

    fn invoices_table(&self, invoices: &[&Invoice], prefix: &str) -> Node {
        let mut children = vec![
            Node::new(
                format!("{prefix}/header/invoice"),
                Role::ColumnHeader,
                "Invoice",
            ),
            Node::new(
                format!("{prefix}/header/customer"),
                Role::ColumnHeader,
                "Customer",
            ),
            Node::new(
                format!("{prefix}/header/amount"),
                Role::ColumnHeader,
                "Amount",
            )
            .variant("end"),
            Node::new(
                format!("{prefix}/header/status"),
                Role::ColumnHeader,
                "Status",
            ),
        ];
        for invoice in invoices {
            let id = format!("{prefix}/row-data/{}", invoice.id);
            children.push(
                Node::new(format!("erp/invoices/row/{}", invoice.id), Role::Row, "")
                    .selected(self.selected_invoice.as_deref() == Some(invoice.id.as_str()))
                    .action(Action::Click)
                    .children(vec![
                        cell(format!("{id}/invoice"), invoice.id.clone()),
                        cell(format!("{id}/customer"), invoice.customer.clone()),
                        cell(
                            format!("{id}/amount"),
                            money(u64::from(invoice.amount_cents)),
                        ),
                        cell(format!("{id}/status"), invoice.status.label()),
                    ]),
            );
        }
        Node::new(format!("{prefix}/table"), Role::Table, "Invoices")
            .style(
                NodeStyle::new()
                    .with_width(Dimension::Percent(100.0))
                    .border(clear_border()),
            )
            .children(children)
    }

    fn invoice_detail(&self) -> Node {
        let Some(invoice) = self
            .selected_invoice
            .as_deref()
            .and_then(|id| self.invoice(id))
        else {
            return empty_state(
                "erp/invoices/detail-empty",
                "No invoice selected",
                "Click a row in the invoice table to view payment details.",
            );
        };
        let mut children = vec![
            detail_row("erp/invoices/detail/id", "Invoice", invoice.id.clone()),
            detail_row(
                "erp/invoices/detail/customer",
                "Customer",
                invoice.customer.clone(),
            ),
            detail_row(
                "erp/invoices/detail/order",
                "Sales order",
                invoice.order_ref.clone(),
            ),
            detail_row(
                "erp/invoices/detail/amount",
                "Amount",
                money(u64::from(invoice.amount_cents)),
            ),
            detail_row("erp/invoices/detail/due", "Due date", invoice.due.clone()),
            detail_row(
                "erp/invoices/detail/status",
                "Status",
                invoice.status.label(),
            ),
        ];
        if invoice.status == InvoiceStatus::Paid {
            children.push(text_node(
                "erp/invoices/detail/paid-note",
                "Payment received in full.",
                12.5,
                400,
                "text.secondary",
            ));
        } else {
            children.push(
                row(
                    "erp/invoices/detail/actions",
                    8.0,
                    vec![Node::new(
                        format!("erp/invoices/pay/{}", invoice.id),
                        Role::Button,
                        "Mark paid",
                    )
                    .action(Action::Click)],
                )
                .style(
                    plain_box()
                        .gap(px(8.0))
                        .with_width(Dimension::Percent(100.0))
                        .align(Align::Center),
                ),
            );
        }
        Node::new("erp/invoices/detail-body", Role::Stack, "")
            .description("stretch")
            .style(NodeStyle::new().gap(px(10.0)))
            .children(children)
    }

    fn suppliers_page(&self) -> Node {
        let cards: Vec<Node> = self
            .suppliers
            .iter()
            .map(|supplier| self.supplier_card(supplier))
            .collect();
        Node::new("erp/suppliers/grid", Role::Row, "Supplier directory")
            .style(
                plain_box()
                    .gap(px(14.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Stretch),
            )
            .children(cards)
    }

    fn supplier_card(&self, supplier: &Supplier) -> Node {
        let spend: u64 = self
            .orders
            .iter()
            .filter(|order| {
                order.supplier_id == supplier.id && order.status != OrderStatus::Rejected
            })
            .map(|order| self.total(order))
            .sum();
        let active = supplier.status == SupplierStatus::Active;
        panel_card(
            &format!("erp/suppliers/card/{}", supplier.id),
            &supplier.name,
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(460.0))
                .with_height(px(250.0)),
            vec![
                row(
                    &format!("erp/suppliers/card/{}/badges", supplier.id),
                    8.0,
                    vec![
                        Node::new(
                            format!("erp/suppliers/status/{}", supplier.id),
                            Role::Badge,
                            supplier.status.label(),
                        ),
                        text_node(
                            format!("erp/suppliers/card/{}/terms", supplier.id),
                            format!("{} · {}", supplier.category, supplier.terms),
                            12.0,
                            400,
                            "text.secondary",
                        ),
                    ],
                ),
                text_node(
                    format!("erp/suppliers/card/{}/contact", supplier.id),
                    format!("{} · {}", supplier.contact, supplier.email),
                    12.5,
                    400,
                    "text.secondary",
                ),
                progress_row(
                    &format!("erp/suppliers/card/{}/on-time", supplier.id),
                    "On-time delivery",
                    &supplier.on_time.to_string(),
                ),
                detail_row(
                    &format!("erp/suppliers/card/{}/spend", supplier.id),
                    "Purchase spend",
                    money(spend),
                ),
                Node::new(
                    format!("erp/suppliers/card/{}/actions", supplier.id),
                    Role::Row,
                    "",
                )
                .style(
                    plain_box()
                        .gap(px(8.0))
                        .with_width(Dimension::Percent(100.0))
                        .align(Align::Center),
                )
                .child(
                    Node::new(
                        format!("erp/suppliers/order/{}", supplier.id),
                        Role::Button,
                        "Create purchase order",
                    )
                    .variant("outline")
                    .description("small")
                    .enabled(active)
                    .action(Action::Click),
                ),
            ],
        )
    }

    fn activity_page(&self) -> Node {
        let items: Vec<Node> = self
            .audit
            .iter()
            .map(|entry| self.audit_item(entry))
            .collect();
        let list = Node::new("erp/activity/list", Role::List, "Audit trail")
            .style(
                NodeStyle::new()
                    .gap(px(2.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .children(items);
        let scroll = Node::new("erp/activity/scroll", Role::Scroll, "Audit entries")
            .style(
                plain_box()
                    .with_width(Dimension::Percent(100.0))
                    .with_height(px(560.0)),
            )
            .child(list);
        let card = panel_card(
            "erp/activity/card",
            "Audit trail",
            NodeStyle::new().min_width(px(0.0)).with_height(px(650.0)),
            vec![scroll],
        );
        Node::new("erp/page/activity", Role::Stack, "")
            .description("stretch")
            .style(
                plain_box()
                    .gap(px(14.0))
                    .min_width(px(0.0))
                    .with_width(Dimension::Percent(100.0)),
            )
            .child(card)
    }

    fn audit_item(&self, entry: &AuditEntry) -> Node {
        Node::new(
            format!("erp/activity/entry/{}", entry.id),
            Role::ListItem,
            entry.message.clone(),
        )
        .description(format!("{} · {}", entry.actor, entry.time))
        .style(
            NodeStyle::new()
                .padding(Edges::xy(px(10.0), px(8.0)))
                .with_width(Dimension::Percent(100.0)),
        )
    }

    fn settings_page(&self) -> Node {
        let threshold_dollars = self.approval_threshold_cents / 100;
        let rules = panel_card(
            "erp/settings/rules-card",
            "Procurement rules",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(360.0)),
            vec![
                Node::new(
                    "erp/settings/threshold",
                    Role::NumberInput,
                    "Approval threshold (USD)",
                )
                .description("min=0 max=100000 step=500")
                .value(threshold_dollars.to_string())
                .action(Action::SetValue),
                text_node(
                    "erp/settings/rules/note",
                    format!(
                        "Orders at or above {} require approval; smaller orders are auto-approved.",
                        money(self.approval_threshold_cents as u64)
                    ),
                    12.0,
                    400,
                    "text.secondary",
                ),
                Node::new(
                    "erp/settings/auto-reorder",
                    Role::Switch,
                    "Auto-reorder alerts",
                )
                .checked(self.auto_reorder)
                .action(Action::Click),
                text_node(
                    "erp/settings/rules/reorder-note",
                    if self.auto_reorder {
                        "Low-stock items are flagged for replenishment in the overview."
                    } else {
                        "Auto-reorder alerts are disabled; monitor stock manually."
                    },
                    12.0,
                    400,
                    "text.tertiary",
                ),
            ],
        );
        let session_info = panel_card(
            "erp/settings/session-card",
            "Session runtime",
            NodeStyle::new()
                .grow(1.0)
                .flex_1(true)
                .min_width(px(0.0))
                .with_height(px(360.0)),
            vec![
                detail_row("erp/settings/session/runtime", "Runtime", "Deterministic Session"),
                detail_row(
                    "erp/settings/session/state",
                    "State",
                    "Serializable ErpApp snapshot",
                ),
                detail_row(
                    "erp/settings/session/actions",
                    "Actions",
                    "Semantic nodes + intents",
                ),
                detail_row("erp/settings/session/undo", "Undo / redo", "Enabled"),
                detail_row("erp/settings/session/checkpoint", "Checkpoints", "Enabled"),
                text_node(
                    "erp/settings/session/note",
                    "The same semantic tree can be rendered by HTML preview or the native wgpu renderer.",
                    12.0,
                    400,
                    "text.secondary",
                ),
            ],
        );
        stretch_row("erp/page/settings", 16.0, vec![rules, session_info])
    }

    fn new_order_dialog(&self, dialog: &NewOrderDialog) -> Node {
        let mut children = vec![
            text_node(
                "erp/dialog/subtitle",
                "Create a purchase order. Orders at or above the approval threshold enter the approval queue.",
                12.5,
                400,
                "text.secondary",
            ),
            text_node(
                "erp/dialog/supplier-label",
                "Supplier",
                12.0,
                500,
                "text.primary",
            ),
            Node::new("erp/dialog/suppliers", Role::Grid, "Suppliers")
                .description("cols=2 gap=6")
                .children(
                    self.suppliers
                        .iter()
                        .map(|supplier| {
                            Node::new(
                                format!("erp/dialog/supplier/{}", supplier.id),
                                Role::Radio,
                                supplier.name.clone(),
                            )
                            .checked(dialog.supplier_id == supplier.id)
                            .action(Action::Click)
                        })
                        .collect::<Vec<_>>(),
                ),
            text_node(
                "erp/dialog/item-label",
                "Item",
                12.0,
                500,
                "text.primary",
            ),
            Node::new("erp/dialog/items", Role::Grid, "Items")
                .description("cols=2 gap=6")
                .children(
                    self.inventory
                        .iter()
                        .map(|item| {
                            Node::new(
                                format!("erp/dialog/item/{}", item.id),
                                Role::Radio,
                                format!("{} · {}", item.id, item.name),
                            )
                            .checked(dialog.item_id == item.id)
                            .action(Action::Click)
                        })
                        .collect::<Vec<_>>(),
                ),
            text_node(
                "erp/dialog/quantity-label",
                "Quantity",
                12.0,
                500,
                "text.primary",
            ),
            row(
                "erp/dialog/quantity-row",
                8.0,
                vec![
                    Node::new("erp/dialog/qty-dec", Role::Button, "-10")
                        .variant("outline")
                        .description("small")
                        .action(Action::Click),
                    Node::new("erp/dialog/quantity", Role::NumberInput, "Quantity")
                        .description("min=1 max=500 step=1")
                        .value(dialog.quantity.clone())
                        .action(Action::SetValue)
                        .style(
                            NodeStyle::new()
                                .with_width(px(140.0))
                                .flex_1(true),
                        ),
                    Node::new("erp/dialog/qty-inc", Role::Button, "+10")
                        .variant("outline")
                        .description("small")
                        .action(Action::Click),
                ],
            )
            .style(
                plain_box()
                    .gap(px(8.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            ),
        ];
        if let Some(error) = &dialog.error {
            children.push(text_node(
                "erp/dialog/error",
                error.clone(),
                12.5,
                500,
                "status.danger.fg",
            ));
        }
        let estimate = self
            .item(&dialog.item_id)
            .zip(dialog.quantity.trim().parse::<u32>().ok())
            .map(|(item, quantity)| {
                money(u64::from(item.unit_cost_cents) * u64::from(quantity.min(500)))
            });
        children.push(text_node(
            "erp/dialog/estimate",
            estimate
                .map(|total| format!("Estimated total: {total}"))
                .unwrap_or_else(|| "Estimated total: —".to_string()),
            12.0,
            400,
            "text.secondary",
        ));
        children.push(
            row(
                "erp/dialog/actions",
                8.0,
                vec![
                    Node::new("erp/dialog/spacer", Role::Spacer, ""),
                    Node::new("erp/dialog/cancel", Role::Button, "Cancel")
                        .variant("outline")
                        .action(Action::Click),
                    Node::new("erp/dialog/create", Role::Button, "Create order")
                        .action(Action::Click),
                ],
            )
            .style(
                plain_box()
                    .gap(px(8.0))
                    .with_width(Dimension::Percent(100.0))
                    .align(Align::Center),
            ),
        );

        Node::new("erp/dialog", Role::Dialog, "New purchase order")
            .action(Action::Close)
            .style(NodeStyle::new().with_width(px(560.0)))
            .children(children)
    }
}

fn legend_row(id: &str, label: &str, value: &str, color: &str) -> Node {
    Node::new(id, Role::Row, "")
        .style(
            plain_box()
                .gap(px(8.0))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center),
        )
        .children(vec![
            text_node(format!("{id}/label"), label, 12.5, 500, "text.primary"),
            Node::new(format!("{id}/spacer"), Role::Spacer, ""),
            text_node(format!("{id}/value"), value, 12.0, 500, color),
        ])
}

fn empty_state(id: &str, title: &str, description: &str) -> Node {
    Node::new(id, Role::Empty, title)
        .description(description)
        .style(
            plain_box()
                .background(token("surface.subtle"))
                .border(Border::all(1.0, token("border.default")))
                .radius(10.0)
                .padding(Edges::all(px(20.0)))
                .gap(px(8.0))
                .with_width(Dimension::Percent(100.0))
                .align(Align::Center),
        )
}
