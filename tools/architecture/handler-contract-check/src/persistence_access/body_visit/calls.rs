use super::super::*;

impl BodyAnalyzer<'_, '_> {
    pub(super) fn handle_expr_call<'ast>(&mut self, call: &'ast ExprCall) {
        if !self.allows_source_class(&call.attrs, "function call") {
            self.resolved_operation_sites
                .insert(std::ptr::from_ref(call) as usize);
            return;
        }
        for argument in &call.args {
            if matches!(argument, Expr::Closure(_)) {
                self.visit_expr(argument);
            }
        }
        let cfg = item_cfg(&self.cfg, &call.attrs);
        let (
            name,
            canonical_name,
            executor_owner,
            rooted_sqlx,
            imported_query,
            path_targets,
            flow_passthrough,
        ) = match call.func.as_ref() {
            Expr::Path(path) => {
                let names = path_names(&path.path);
                // A block-local `use sqlx::query as q` renames the callee
                // without changing what it constructs, so the decision has
                // to be made on the path it resolves to.
                let canonical = self.canonical_names(names.clone());
                let canonical_name = canonical.last().cloned().unwrap_or_default();
                // The row keeps the name the source writes; only the
                // dispatch below follows the alias to what it constructs.
                let name = names.last().cloned().unwrap_or_default();
                // A local binding can name an executor, and the call
                // through it is that executor.
                let stored_executor = (names.len() == 1)
                    .then(|| {
                        self.lookup(&names[0])
                            .and_then(|info| info.executor_callable.clone())
                    })
                    .flatten();
                let canonical_name = stored_executor.clone().unwrap_or(canonical_name);
                let canonical = match &stored_executor {
                    Some(method) => {
                        vec!["sqlx".to_owned(), "Executor".to_owned(), method.clone()]
                    }
                    None => canonical,
                };
                let rooted_sqlx = path_is_sqlx(&names, self.symbols)
                    || path_is_sqlx(&canonical, self.symbols)
                    || stored_executor.is_some();
                let imported_query = names.len() == 1
                    && (self.symbols.query_callables.contains(&name)
                        || self.symbols.query_callables.contains(&canonical_name)
                        || self.lookup(&name).is_some_and(|info| info.query_callable));
                let mut path_targets = targets_for_names(&canonical, self.symbols);
                path_targets.extend(targets_for_names(&names, self.symbols));
                (
                    name,
                    canonical_name,
                    canonical
                        .iter()
                        .nth_back(1)
                        .is_some_and(|segment| segment == "Executor"),
                    rooted_sqlx,
                    imported_query,
                    path_targets,
                    is_flow_passthrough_call(&names),
                )
            }
            // `(sqlx::query)(SQL)` names the same callable as `sqlx::query`;
            // the parentheses do not change what it constructs.
            callee => {
                let info = self.info_from_expr(callee);
                let executor = info.executor_callable.clone();
                let name = executor.clone().unwrap_or_else(|| {
                    info.query_callable
                        .then(|| "query".to_owned())
                        .unwrap_or_default()
                });
                (
                    name.clone(),
                    name,
                    executor.is_some(),
                    executor.is_some() || info.query_callable,
                    info.query_callable,
                    TargetSet::new(),
                    false,
                )
            }
        };
        let query_builder_constructor = rooted_sqlx
            && canonical_name == "new"
            && matches!(
                call.func.as_ref(),
                Expr::Path(path)
                    if self
                        .canonical_names(path_names(&path.path))
                        .iter()
                        .nth_back(1)
                        .is_some_and(|segment| segment == "QueryBuilder")
            );
        let query = (rooted_sqlx && (is_query_name(&name) || is_query_name(&canonical_name)))
            || imported_query
            || query_builder_constructor;
        let has_path_targets = !path_targets.is_empty();
        if query {
            self.resolved_operation_sites
                .insert(std::ptr::from_ref(call) as usize);
            let fingerprint = self.fingerprint_with_sql_source(
                canonical_call(call),
                call.args.first(),
            );
            self.add(
                PersistenceTarget::Sqlx,
                PersistenceOperation::Query,
                &name,
                &cfg,
                fingerprint.clone(),
            );
            if canonical_name == "raw_sql" {
                self.add(
                    PersistenceTarget::Sqlx,
                    PersistenceOperation::RawSql,
                    &name,
                    &cfg,
                    fingerprint.clone(),
                );
            }
            if self.statement_takes_advisory_lock(&fingerprint) {
                self.add(
                    PersistenceTarget::Sqlx,
                    PersistenceOperation::AdvisoryLock,
                    &name,
                    &cfg,
                    fingerprint,
                );
            }
            if let Some(argument) = call.args.first() {
                match self.sql_expression_kind(argument) {
                    SqlExpressionKind::Static => {}
                    SqlExpressionKind::Included => self.errors.push(format!(
                        "{} passes include_str! SQL whose content is outside the persistence snapshot; mount and fingerprint the included SQL source explicitly",
                        self.enclosing
                    )),
                    SqlExpressionKind::Environment => self.errors.push(format!(
                        "{} passes env! SQL whose expanded content is outside the persistence snapshot; pin the SQL in reviewed source",
                        self.enclosing
                    )),
                    kind @ (SqlExpressionKind::Nonliteral | SqlExpressionKind::Interpolated) => {
                        self.add(
                            PersistenceTarget::Sqlx,
                            match kind {
                                SqlExpressionKind::Interpolated => {
                                    PersistenceOperation::InterpolatedSql
                                }
                                SqlExpressionKind::Nonliteral => {
                                    PersistenceOperation::NonliteralSql
                                }
                                SqlExpressionKind::Static
                                | SqlExpressionKind::Included
                                | SqlExpressionKind::Environment => {
                                    unreachable!()
                                }
                            },
                            &name,
                            &cfg,
                            normalized_tokens(argument),
                        );
                    }
                }
            }
        } else if let Some(operation) = PersistenceOperation::from_executor_method(&canonical_name)
            .filter(
            |_| {
                rooted_sqlx
                    || has_path_targets
                    || (matches!(call.func.as_ref(), Expr::Path(path) if path.path.segments.len() >= 2)
                        && call
                            .args
                            .first()
                            .is_some_and(|receiver| !self.flow_of_expr(receiver).is_empty()))
            },
        )
        {
            self.resolved_operation_sites
                .insert(std::ptr::from_ref(call) as usize);
            // The trait can be imported under another name, and `prepare`
            // receives its statement the same way the executors do.
            let ufcs_executor_sql = matches!(
                operation,
                PersistenceOperation::Execute
                    | PersistenceOperation::Fetch
                    | PersistenceOperation::FetchAll
                    | PersistenceOperation::FetchMany
                    | PersistenceOperation::FetchOne
                    | PersistenceOperation::FetchOptional
                    | PersistenceOperation::PrepareStatement
            ) && rooted_sqlx
                && executor_owner
                && call.args.first().is_some_and(|receiver| {
                    let flow = self.flow_of_expr(receiver);
                    !flow.is_empty() && !flow.has_stage(FlowStage::Query)
                })
                // The second argument is the statement only when it is not an
                // already built query, exactly as in the method form.
                && call.args.get(1).is_some_and(|argument| {
                    !self.flow_of_expr(argument).has_stage(FlowStage::Query)
                });
            let mut targets = path_targets;
            for argument in &call.args {
                targets.extend(self.flow_of_expr(argument).targets());
            }
            if targets.is_empty() {
                targets.insert(PersistenceTarget::Sqlx);
            }
            for target in targets {
                let prepared_statement_sql = name == "new"
                    && target == PersistenceTarget::PreparedStatement
                    && call.args.first().is_some();
                let raw_sql_argument = if prepared_statement_sql {
                    call.args.first()
                } else if ufcs_executor_sql {
                    call.args.get(1)
                } else {
                    None
                };
                let operation = match (name.as_str(), target) {
                    ("new", PersistenceTarget::PreparedStatement)
                    | ("new", PersistenceTarget::SqlQueryHolder)
                    | ("with_capacity_like_cpp", PersistenceTarget::PreparedStatement) => {
                        PersistenceOperation::StatementBuilder
                    }
                    ("new", PersistenceTarget::SqlTransaction) => {
                        PersistenceOperation::TransactionConstruct
                    }
                    ("new", _) => PersistenceOperation::PathReference,
                    _ => operation,
                };
                let fingerprint = if raw_sql_argument.is_some() {
                    self.fingerprint_with_sql_source(canonical_call(call), raw_sql_argument)
                } else {
                    canonical_call(call)
                };
                self.add(target, operation, &name, &cfg, fingerprint.clone());
                if let Some(argument) = raw_sql_argument {
                    self.add(
                        target,
                        PersistenceOperation::RawSql,
                        &name,
                        &cfg,
                        fingerprint.clone(),
                    );
                    if self.statement_takes_advisory_lock(&fingerprint) {
                        self.add(
                            target,
                            PersistenceOperation::AdvisoryLock,
                            &name,
                            &cfg,
                            fingerprint.clone(),
                        );
                    }
                    match self.sql_expression_kind(argument) {
                        SqlExpressionKind::Static => {}
                        SqlExpressionKind::Included => self.errors.push(format!(
                            "{} passes include_str! SQL whose content is outside the persistence snapshot; mount and fingerprint the included SQL source explicitly",
                            self.enclosing
                        )),
                        SqlExpressionKind::Environment => self.errors.push(format!(
                            "{} passes env! SQL whose expanded content is outside the persistence snapshot; pin the SQL in reviewed source",
                            self.enclosing
                        )),
                        SqlExpressionKind::Nonliteral => self.add(
                            target,
                            PersistenceOperation::NonliteralSql,
                            &name,
                            &cfg,
                            fingerprint.clone(),
                        ),
                        SqlExpressionKind::Interpolated => self.add(
                            target,
                            PersistenceOperation::InterpolatedSql,
                            &name,
                            &cfg,
                            fingerprint.clone(),
                        ),
                    }
                }
            }
        }

        let known_persistence_call = query
            || (PersistenceOperation::from_executor_method(&name).is_some()
                && (rooted_sqlx
                    || has_path_targets
                    || (matches!(call.func.as_ref(), Expr::Path(path) if path.path.segments.len() >= 2)
                        && call
                            .args
                            .first()
                            .is_some_and(|receiver| !self.flow_of_expr(receiver).is_empty()))));
        if let Expr::Path(path) = call.func.as_ref()
            && is_standard_replacement(&self.canonical_local_path_names(path_names(&path.path)))
            && let Some(binding) = call.args.first().and_then(mutable_storage_receiver_name)
            && let Some(previous) = self.lookup(&binding).cloned()
        {
            self.replacement_result_infos
                .borrow_mut()
                .entry(call as *const ExprCall as usize)
                .or_default()
                .union(&previous);
        }
        if !flow_passthrough && !known_persistence_call {
            for argument in &call.args {
                let flow = self.flow_of_expr(argument);
                self.record_persistence_escape(
                    &flow,
                    PersistenceOperation::ArgumentEscape,
                    &name,
                    &cfg,
                    normalized_tokens(argument),
                );
            }
        }
        if matches!(
            name.as_str(),
            "push" | "push_back" | "push_front" | "insert" | "extend" | "append"
        ) && matches!(call.func.as_ref(), Expr::Path(path) if path.path.segments.len() >= 2)
            && let Some(receiver_name) = call.args.first().and_then(mutable_storage_receiver_name)
        {
            let mut stored = self.lookup(&receiver_name).cloned().unwrap_or_default();
            let before = stored.clone();
            for argument in call.args.iter().skip(1) {
                stored.union(&self.info_from_expr(argument));
            }
            if stored != before {
                self.assign(&receiver_name, stored);
            }
        }
        if matches!(call.func.as_ref(), Expr::Path(path) if path.path.segments.len() >= 2)
            && matches!(name.as_str(), "replace" | "write")
            && let Some(receiver_name) = call.args.first().and_then(mutable_storage_receiver_name)
            && let Some(replacement) = call.args.iter().nth(1)
        {
            self.assign(&receiver_name, self.info_from_expr(replacement));
        }
        if let Expr::Path(path) = call.func.as_ref()
            && is_standard_replacement(&self.canonical_local_path_names(path_names(&path.path)))
            && name == "take"
            && let Some(receiver_name) = call.args.first().and_then(mutable_storage_receiver_name)
        {
            self.assign(&receiver_name, VariableInfo::default());
        }
        if matches!(call.func.as_ref(), Expr::Path(path) if path.path.segments.len() >= 2)
            && name == "swap"
            && let (Some(left), Some(right)) = (
                call.args.first().and_then(mutable_storage_receiver_name),
                call.args.get(1).and_then(mutable_storage_receiver_name),
            )
        {
            let mut merged = self.lookup(&left).cloned().unwrap_or_default();
            merged.union(&self.lookup(&right).cloned().unwrap_or_default());
            self.assign(&left, merged.clone());
            self.assign(&right, merged);
        }
        let argument_infos = call
            .args
            .iter()
            .map(|argument| self.info_from_expr(argument))
            .collect::<Vec<_>>();
        for (index, argument) in call.args.iter().enumerate() {
            let Some(binding) = mutable_storage_receiver_name(argument) else {
                continue;
            };
            let mut updated = self.lookup(&binding).cloned().unwrap_or_default();
            for (other_index, info) in argument_infos.iter().enumerate() {
                if other_index != index {
                    updated.union(info);
                }
            }
            self.assign(&binding, updated);
        }
        if let Expr::Path(path) = call.func.as_ref() {
            let names = path_names(&path.path);
            let callee = names.last().cloned().unwrap_or_default();
            let package_key = self.package_function_key(names.clone());
            let effects = (names.len() == 1)
                .then(|| self.symbols.function_mutable_writes.get(&callee))
                .flatten()
                .or_else(|| {
                    self.symbols
                        .package_function_mutable_writes
                        .get(&package_key)
                })
                .cloned()
                .unwrap_or_default();
            for (index, effect) in effects {
                let Some(place) = call.args.get(index).and_then(mutable_storage_place) else {
                    continue;
                };
                let effect = self.apply_inferred_args(
                    &effect,
                    self.symbols
                        .function_generic_params
                        .get(&callee)
                        .or_else(|| {
                            self.symbols
                                .package_function_generic_params
                                .get(&package_key)
                        }),
                    self.symbols
                        .function_generic_input_params
                        .get(&callee)
                        .or_else(|| {
                            self.symbols
                                .package_function_generic_input_params
                                .get(&package_key)
                        }),
                    &call.args,
                );
                union_into_assignment_place(self, place, &effect);
            }
        }
        let callee_info = self.info_from_expr(&call.func);
        for (captured, info) in self.closure_mutations_for_args(&callee_info, &argument_infos) {
            self.assign(&captured, info);
        }
        if !known_persistence_call && !flow_passthrough {
            let before_callback = self.scopes.clone();
            let called_inputs = match call.func.as_ref() {
                Expr::Path(path) if path.qself.is_none() && path.path.segments.len() == 1 => {
                    last_path_name(&path.path)
                        .and_then(|name| self.symbols.function_called_inputs.get(&name))
                        .cloned()
                        .unwrap_or_default()
                }
                _ => BTreeSet::new(),
            };
            for index in called_inputs {
                let Some(info) = argument_infos.get(index) else {
                    continue;
                };
                for (captured, mutation) in self.closure_mutations_for_args(info, &[]) {
                    self.assign(&captured, mutation);
                }
            }
            let after_callback = self.scopes.clone();
            self.scopes = before_callback;
            merge_scope_stacks(&mut self.scopes, &after_callback);
            self.bump_context();
        }
        self.visit_expr(&call.func);
        for argument in &call.args {
            if !matches!(argument, Expr::Closure(_)) {
                self.visit_expr(argument);
            }
        }
    }

    pub(super) fn handle_expr_method_call<'ast>(&mut self, method: &'ast ExprMethodCall) {
        if !self.allows_source_class(&method.attrs, "method call") {
            self.resolved_operation_sites
                .insert(std::ptr::from_ref(method) as usize);
            return;
        }
        for argument in &method.args {
            if matches!(argument, Expr::Closure(_)) {
                self.visit_expr(argument);
            }
        }
        let cfg = item_cfg(&self.cfg, &method.attrs);
        let name = normalized_ident(&method.method);
        let receiver = self.flow_of_expr(&method.receiver);
        if receiver.is_empty()
            && self.is_unresolved_opaque_call(&method.receiver)
            && matches!(
                name.as_str(),
                "pool"
                    | "acquire"
                    | "begin"
                    | "prepare"
                    | "query"
                    | "execute"
                    | "fetch"
                    | "fetch_all"
                    | "fetch_many"
                    | "fetch_one"
                    | "fetch_optional"
            )
        {
            self.errors.push(format!(
                "{} invokes persistence-shaped method {name} on a zero-argument opaque return whose concrete flow is not represented",
                self.enclosing
            ));
        }
        let mut bound_parameter = false;
        let validated_flow_passthrough = FLOW_PASSTHROUGH_METHODS.contains(&name.as_str())
            || (name == "bind" && receiver.has_stage(FlowStage::Query));
        let operation = if is_query_name(&name) && !receiver.0.is_empty() {
            Some(PersistenceOperation::Query)
        } else if matches!(name.as_str(), "push" | "push_unseparated" | "separated")
            && receiver.targets().contains(&PersistenceTarget::Sqlx)
        {
            Some(PersistenceOperation::RawSql)
        } else if matches!(
            name.as_str(),
            "push_bind" | "push_bind_unseparated" | "push_bindings" | "push_values" | "push_tuples"
        ) && (receiver.targets().contains(&PersistenceTarget::Sqlx)
            || receiver.has_stage(FlowStage::Query))
        {
            // A bind changes what the builder sends, so the call carries a row
            // — but the value is a parameter, not a statement, and it is kept
            // out of SQL-content classification below.
            bound_parameter = true;
            Some(PersistenceOperation::RawSql)
        } else {
            PersistenceOperation::from_executor_method(&name)
        };
        let mut valid_persistence_method = false;
        if let Some(operation) = operation {
            let valid = match operation {
                PersistenceOperation::Commit | PersistenceOperation::Rollback => {
                    receiver.has_stage(FlowStage::Transaction)
                        || receiver
                            .targets()
                            .contains(&PersistenceTarget::SqlTransaction)
                        || receiver
                            .targets()
                            .contains(&PersistenceTarget::SqlxTransaction)
                        || (matches!(
                            name.as_str(),
                            "commit_transaction" | "commit_transaction_with_outcome_like_cpp"
                        ) && !receiver.0.is_empty())
                }
                PersistenceOperation::Begin => !receiver.pool_targets().is_empty(),
                PersistenceOperation::Query
                | PersistenceOperation::PoolAccess
                | PersistenceOperation::PrepareStatement
                | PersistenceOperation::DirectQuery
                | PersistenceOperation::DirectExecute
                | PersistenceOperation::RawSql
                | PersistenceOperation::TransactionAppend
                | PersistenceOperation::GeneratedIdRead
                | PersistenceOperation::AdvisoryLock
                | PersistenceOperation::NonliteralSql
                | PersistenceOperation::InterpolatedSql => !receiver.0.is_empty(),
                _ => {
                    receiver.has_stage(FlowStage::Query)
                        || receiver.has_stage(FlowStage::Transaction)
                        || !receiver.pool_targets().is_empty()
                }
            };
            if valid {
                valid_persistence_method = true;
                self.resolved_operation_sites
                    .insert(std::ptr::from_ref(method) as usize);
                // An executor is handed either a statement or an already built
                // query. `pool.execute(sqlx::query("…"))` is the second, and
                // reading it as raw SQL would report ordinary typed execution
                // as dynamic.
                let executor_consumes_raw_sql = matches!(
                    operation,
                    PersistenceOperation::Execute
                        | PersistenceOperation::Fetch
                        | PersistenceOperation::FetchAll
                        | PersistenceOperation::FetchMany
                        | PersistenceOperation::FetchOne
                        | PersistenceOperation::FetchOptional
                ) && !receiver.has_stage(FlowStage::Query)
                    && method.args.first().is_some_and(|argument| {
                        !self.flow_of_expr(argument).has_stage(FlowStage::Query)
                    });
                let mut targets = receiver.targets();
                for argument in &method.args {
                    targets.extend(self.flow_of_expr(argument).targets());
                }
                for target in targets {
                    let fingerprint = self
                        .fingerprint_with_sql_source(canonical_method(method), method.args.first());
                    self.add(target, operation, &name, &cfg, fingerprint.clone());
                    if executor_consumes_raw_sql
                        || operation == PersistenceOperation::PrepareStatement
                    {
                        self.add(
                            target,
                            PersistenceOperation::RawSql,
                            &name,
                            &cfg,
                            fingerprint.clone(),
                        );
                    }
                    if (matches!(
                        operation,
                        PersistenceOperation::DirectQuery
                            | PersistenceOperation::RawSql
                            // `prepare` receives the statement itself, so its
                            // text belongs to the inventory like any other.
                            | PersistenceOperation::PrepareStatement
                    ) || executor_consumes_raw_sql)
                        && !bound_parameter
                    {
                        if self.statement_takes_advisory_lock(&fingerprint) {
                            self.add(
                                target,
                                PersistenceOperation::AdvisoryLock,
                                &name,
                                &cfg,
                                fingerprint.clone(),
                            );
                        }
                    }
                    if (matches!(
                        operation,
                        PersistenceOperation::DirectQuery
                            | PersistenceOperation::DirectExecute
                            | PersistenceOperation::RawSql
                            // A prepared statement is supplied the same way any
                            // other raw SQL is, so it is classified the same:
                            // dynamic text is recorded, and text the snapshot
                            // cannot see is refused.
                            | PersistenceOperation::PrepareStatement
                    ) || executor_consumes_raw_sql)
                        && !bound_parameter
                    {
                        let Some(argument) = method.args.first() else {
                            continue;
                        };
                        match self.sql_expression_kind(argument) {
                            SqlExpressionKind::Static => {}
                            SqlExpressionKind::Included => self.errors.push(format!(
                                "{} passes include_str! SQL whose content is outside the persistence snapshot; mount and fingerprint the included SQL source explicitly",
                                self.enclosing
                            )),
                            SqlExpressionKind::Environment => self.errors.push(format!(
                                "{} passes env! SQL whose expanded content is outside the persistence snapshot; pin the SQL in reviewed source",
                                self.enclosing
                            )),
                            kind @ (SqlExpressionKind::Nonliteral
                            | SqlExpressionKind::Interpolated) => self.add(
                                target,
                                match kind {
                                    SqlExpressionKind::Interpolated => {
                                        PersistenceOperation::InterpolatedSql
                                    }
                                    SqlExpressionKind::Nonliteral => {
                                        PersistenceOperation::NonliteralSql
                                    }
                                    SqlExpressionKind::Static
                                    | SqlExpressionKind::Included
                                    | SqlExpressionKind::Environment => {
                                        unreachable!()
                                    }
                                },
                                &name,
                                &cfg,
                                normalized_tokens(argument),
                            ),
                        }
                    }
                }
            }
        }
        if !valid_persistence_method
            && !self.generic_function_params.is_empty()
            && PersistenceOperation::from_executor_method(&name).is_some()
            && self.receiver_type_is_parameter_free(&method.receiver)
        {
            self.resolved_operation_sites
                .insert(std::ptr::from_ref(method) as usize);
        }
        if !valid_persistence_method && !validated_flow_passthrough {
            if receiver.has_stage(FlowStage::Transaction) {
                self.record_persistence_escape(
                    &receiver,
                    PersistenceOperation::ArgumentEscape,
                    &format!("receiver:{name}"),
                    &cfg,
                    normalized_tokens(&method.receiver),
                );
            } else {
                self.record_pool_escape(
                    &receiver,
                    PersistenceOperation::ArgumentEscape,
                    &format!("receiver:{name}"),
                    &cfg,
                    normalized_tokens(&method.receiver),
                );
            }
        }

        if !valid_persistence_method && !validated_flow_passthrough {
            for argument in &method.args {
                let flow = self.flow_of_expr(argument);
                self.record_pool_escape(
                    &flow,
                    PersistenceOperation::ArgumentEscape,
                    &name,
                    &cfg,
                    normalized_tokens(argument),
                );
            }
        }
        if matches!(
            name.as_str(),
            "push"
                | "push_back"
                | "push_front"
                | "insert"
                | "get_or_insert"
                | "get_or_insert_with"
                | "extend"
                | "append"
                | "replace"
        ) {
            let mut stored = VariableInfo::default();
            for argument in &method.args {
                stored.union(&self.info_from_expr(argument));
            }
            union_into_assignment_place(self, &method.receiver, &stored);
        }
        let sql_mutation_argument = match name.as_str() {
            "push_str" | "push" | "extend" | "append" => method.args.first(),
            "insert_str" | "insert" | "replace_range" => method.args.get(1),
            "clear" | "truncate" | "remove" | "pop" | "retain" | "drain" | "split_off" => None,
            _ => None,
        };
        if matches!(
            name.as_str(),
            "push_str"
                | "push"
                | "extend"
                | "append"
                | "insert_str"
                | "insert"
                | "replace_range"
                | "clear"
                | "truncate"
                | "remove"
                | "pop"
                | "retain"
                | "drain"
                | "split_off"
        ) {
            let mut sql_sources = BTreeSet::from([normalized_tokens(method)]);
            if let Some(argument) = sql_mutation_argument {
                sql_sources.extend(self.sql_sources(argument));
            }
            let appended = VariableInfo {
                sql_expression: sql_mutation_argument
                    .map(|argument| self.sql_expression_kind(argument))
                    .unwrap_or(SqlExpressionKind::Nonliteral),
                sql_sources,
                ..VariableInfo::default()
            };
            union_into_assignment_place(self, &method.receiver, &appended);
        }
        let (receiver_effect, parameter_effects) = self.method_mutation_effects(method);
        if receiver_effect != VariableInfo::default() {
            union_into_assignment_place(self, &method.receiver, &receiver_effect);
        }
        for (index, effect) in parameter_effects {
            let Some(place) = method.args.get(index).and_then(mutable_storage_place) else {
                continue;
            };
            union_into_assignment_place(self, place, &effect);
        }
        self.visit_expr(&method.receiver);
        for argument in &method.args {
            if !matches!(argument, Expr::Closure(_)) {
                self.visit_expr(argument);
            }
        }
        if CLOSURE_INVOKING_METHODS.contains(&name.as_str())
            || (!valid_persistence_method
                && method
                    .args
                    .iter()
                    .any(|argument| matches!(argument, Expr::Closure(_))))
        {
            let pre_call_scopes = self.scopes.clone();
            let mut callback_argument = self.info_from_expr(&method.receiver);
            for argument in &method.args {
                if !matches!(argument, Expr::Closure(_)) {
                    callback_argument.union(&self.info_from_expr(argument));
                }
            }
            for argument in &method.args {
                let info = self.info_from_expr(argument);
                let mutations = self
                    .closure_mutations_for_args(&info, std::slice::from_ref(&callback_argument));
                for (captured, info) in mutations {
                    self.assign(&captured, info);
                }
            }
            let post_call_scopes = self.scopes.clone();
            self.scopes = pre_call_scopes;
            merge_scope_stacks(&mut self.scopes, &post_call_scopes);
            self.bump_context();
        }
    }
}
