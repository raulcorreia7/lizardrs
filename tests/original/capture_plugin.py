"""Capture original analyzer calls without changing their results."""

from collections.abc import Iterator
import json
import os
import struct

from lizard_core.file_analyzer import FileAnalyzer


_CURRENT_TEST = ["<unknown>"]
_CASES = {}
_ORIGINAL = FileAnalyzer.analyze_source_code
_FUNCTION_DEFAULT_METRICS = {"max_nesting_depth", "fan_in", "fan_out", "general_fan_out"}
_FUNCTION_EXTENSION_METRICS = {
    "cognitive": {"cognitive_complexity"},
    "complextags": {"complex_tags"},
    "dependencycount": {"dependency_count"},
    "duplicated_param_list": {
        "parameter_list_duplicated_in_files",
        "parameter_list_duplicates",
    },
    "exitcount": {"exit_count"},
    "gotocount": {"goto_count"},
    "halstead": {"halstead_difficulty", "halstead_effort", "halstead_volume"},
    "io": {"fan_in", "fan_out", "general_fan_out"},
    "ns": {"max_nested_structures"},
    "statementcount": {"statement_count"},
}
_FILE_EXTENSION_METRICS = {
    "boolcount": {"bool_count"},
    "wordcount": {"wordCount"},
}


def _hex(value):
    return value.encode("utf-8").hex()


def _value(value):
    if value is None:
        return "n"
    if isinstance(value, bool):
        return "b1" if value else "b0"
    if isinstance(value, int):
        return "i" + str(value)
    if isinstance(value, float):
        return "f" + struct.pack(">d", value).hex()
    if isinstance(value, str):
        return "s" + _hex(value)
    return "j" + _hex(json.dumps(value, sort_keys=True, separators=(",", ":"), default=str))


def _metrics(instance, allowed):
    return ";".join(
        _hex(name) + "=" + _value(getattr(instance, name))
        for name in sorted(allowed)
        if hasattr(instance, name)
    )


def _joined(values):
    return _hex("\x1f".join(values))


def _function(function, allowed_metrics):
    names = function._parameter_names
    fields = [
        "M",
        _hex(function.name),
        _hex(function.long_name),
        str(function.start_line),
        str(function.end_line),
        str(function.nloc),
        str(function.cyclomatic_complexity),
        str(function.token_count),
        str(function.parameter_count),
        str(function.length),
        _hex(function.location),
        _joined(function.full_parameters),
        "-" if names is None else _joined(names),
        str(function.top_nesting_level),
        "1" if function.defined_in_function else "0",
        _hex(",".join(sorted(function.forgiven_metrics))),
        _metrics(function, allowed_metrics),
    ]
    return "|".join(fields)


def _file(fileinfo, file_metrics, function_metrics):
    lines = [
        "|".join([
            "F",
            str(fileinfo.nloc),
            str(fileinfo.token_count),
            _metrics(fileinfo, file_metrics),
        ])
    ]
    lines.extend(_function(function, function_metrics) for function in fileinfo.function_list)
    return "\n".join(lines)


def _processor_name(processor):
    cls = processor if isinstance(processor, type) else processor.__class__
    module = getattr(processor, "__module__", None) or getattr(cls, "__module__", "")
    prefix = "lizard_ext.lizard"
    if module.startswith(prefix):
        return module[len(prefix):]
    if module.startswith("lizard_core."):
        return None
    return "custom:" + module + ":" + cls.__name__


def _extension_names(processors):
    names = []
    for processor in processors:
        name = _processor_name(processor)
        if name is not None:
            names.append(name)
    return names


def _wrapped(self, filename, code):
    processors = self.processors
    if isinstance(processors, Iterator):
        processors = list(processors)
        self.processors = processors
    names = _extension_names(processors)
    key = (filename, code, tuple(names))
    record = _CASES.setdefault(key, {
        "filename": filename,
        "source": code,
        "extensions": names,
        "tests": set(),
    })
    record["tests"].add(_CURRENT_TEST[0])
    try:
        result = _ORIGINAL(self, filename, code)
    except Exception as error:
        record["error"] = type(error).__name__ + ": " + str(error)
        raise
    function_metrics = set(_FUNCTION_DEFAULT_METRICS)
    file_metrics = set()
    for name in names:
        function_metrics.update(_FUNCTION_EXTENSION_METRICS.get(name, set()))
        file_metrics.update(_FILE_EXTENSION_METRICS.get(name, set()))
    record["expected"] = _file(result, file_metrics, function_metrics)
    return result


def pytest_configure(config):
    FileAnalyzer.analyze_source_code = _wrapped


def pytest_runtest_setup(item):
    _CURRENT_TEST[0] = item.nodeid


def pytest_sessionfinish(session, exitstatus):
    destination = os.environ.get("LIZARD_CAPTURE_OUT")
    if not destination:
        return
    records = []
    for record in _CASES.values():
        record = dict(record)
        record["tests"] = sorted(record["tests"])
        records.append(record)
    with open(destination, "w", encoding="utf-8") as output:
        json.dump(records, output, ensure_ascii=True, indent=2)
