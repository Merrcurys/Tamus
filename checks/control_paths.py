"""Follow up the exact actions without an LLVM hit in run 48.

Each entry names a test that drives the actual editor. Keep the primary
mapping and its independent profiles intact. The denominator is fixed even
if later builds stop instrumenting a source line.
"""
from port_status import require


SCENARIOS = """FUNCTION_TYPE MODEL_PROPETIES|properties_choose_each_standard_process_kind_and_a_sheet_status_in_the_visible_editor
JOIN_ARROWS|join_window_cancels_then_keeps_the_chosen_path_and_restores_both_on_undo
ARROW_COPY_VISUAL SET_ARROW_TILDA|right_click_places_a_leader_and_copies_style_only_to_matching_streams
CENTER_ALL_SECTORS CENTER_ADDED_SECTORS|aligning_a_block_or_sheet_and_switching_the_grid_respects_the_saved_project
TUNNEL_ARROW|missing_connection_becomes_a_local_then_inherited_tunnel_from_the_inspector
Action.ChangePassword|personal_key_window_replaces_only_after_review_and_preserves_a_draft
Action.AddTableColumn Action.RemoveReportSelectedComponents|report_form_inserts_and_removes_one_column_or_a_whole_section
JavaScriptConsole|debugger_menu_steps_then_copies_the_actual_result_without_changing_the_project
CreateFunction DeleteModel|model_menu_creates_a_second_model_and_deletes_it_only_after_confirmation
refresh_current_page|refresh_button_loads_new_text_once_into_the_same_history_entry
Action.EListProperties Action.DeleteElementList|editing_matrix_labels_preserves_links_and_deletion_waits_for_confirmation
TableViewPreferencies|restoring_hidden_columns_keeps_the_selection_filter_and_saved_order
Action.QualifiersQualifierAttributes Action.ConvertQualifierToElements Action.ElementsToQualifier|group_menu_splits_and_joins_a_nested_list_after_the_preview
Action.CopyTableElementToOtherElement|nested_row_copy_creates_a_new_row_only_for_the_chosen_recipient
Action.Recalculate|catalog_recalculate_updates_manual_cells_and_can_be_undone_after_a_quantity_change
MoveAttributeUp MoveAttributeDown|header_moves_shared_columns_in_both_directions_only_when_applied"""


def mapping():
    names = {}
    for pair in SCENARIOS.splitlines():
        keys, test = pair.split("|")
        for key in keys.split():
            require(key not in names, f"Две проверки одного действия · {key}")
            names[key] = test
    return names


def controls(sites):
    tests = mapping()
    rows = []
    remaining = set(tests)
    for path, number, hit, pairs in sites:
        refs = []
        for key, _ in pairs:
            if key in tests:
                require(key in remaining and path.startswith("rust/desktop/"),
                        f"Недействительная ссылка на интерфейс · {key}")
                remaining.remove(key)
                refs.append([key, tests[key]])
        if refs:
            rows.append([path, number, hit, refs])
    require(not remaining, f"Отсутствуют ссылки на команды · {sorted(remaining)}")
    return rows


def results(sites, names, records):
    expected = {key: (test, seen) for _, _, seen, pairs in controls(sites) for key, test in pairs}
    found = {}
    passed = set(names)
    tests = {}
    for key, target, full, linked in records:
        require(key in expected and key not in found and target == "desktop" and full in passed,
                f"Неверный результат проверки интерфейса · {key}")
        test, seen = expected[key]
        require(full.startswith("desktop::") and full.split("::")[-1] == test
                and tests.setdefault(test, full) == full,
                f"Указан другой тест интерфейса · {key}")
        require(linked is None or (type(linked) is bool and seen is not None),
                f"Нет исходного счётчика · {key}")
        found[key] = linked
    require(found.keys() == expected.keys(), "Неполный список проверок интерфейса")
    # Require a hit in BOTH runs. Never promote a hit from an isolated
    # profile to the ordinary run, or assign a hit to an absent counter.
    return {
        "confirmed": sorted(key for key, hit in found.items() if hit and expected[key][1]),
        "missing": sorted(key for key, hit in found.items() if not hit or not expected[key][1]),
        "unmeasured": sorted(key for key, hit in found.items() if hit is None),
        "tests": len(tests),
    }
