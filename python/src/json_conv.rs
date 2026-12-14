use std::collections::BTreeMap;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use pyo3::IntoPyObjectExt;
use serde_json::{Map, Value};

pub fn json_to_py(py: Python<'_>, val: &Value) -> PyResult<Py<PyAny>> {
    Ok(match val {
        Value::Null => py.None(),
        Value::Bool(b) => b.into_py_any(py)?,
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.into_py_any(py)?
            } else if let Some(u) = n.as_u64() {
                u.into_py_any(py)?
            } else if let Some(f) = n.as_f64() {
                f.into_py_any(py)?
            } else {
                py.None()
            }
        }
        Value::String(s) => s.into_py_any(py)?,
        Value::Array(arr) => {
            let list = PyList::empty(py);
            for item in arr {
                list.append(json_to_py(py, item)?)?;
            }
            list.into_py_any(py)?
        }
        Value::Object(map) => {
            let dict = PyDict::new(py);
            for (k, v) in map {
                dict.set_item(k, json_to_py(py, v)?)?;
            }
            dict.into_py_any(py)?
        }
    })
}

pub fn py_to_json(obj: &Bound<'_, PyAny>) -> PyResult<Value> {
    if obj.is_none() {
        return Ok(Value::Null);
    }
    if let Ok(b) = obj.extract::<bool>() {
        return Ok(Value::Bool(b));
    }
    if let Ok(i) = obj.extract::<i64>() {
        return Ok(Value::Number(i.into()));
    }
    if let Ok(f) = obj.extract::<f64>() {
        return Ok(serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null));
    }
    if let Ok(s) = obj.extract::<String>() {
        return Ok(Value::String(s));
    }
    if let Ok(dict) = obj.cast::<PyDict>() {
        let mut map = Map::new();
        for (k, v) in dict.iter() {
            let ks: String = k.extract().map_err(|_| PyValueError::new_err("Dict keys must be strings"))?;
            map.insert(ks, py_to_json(&v)?);
        }
        return Ok(Value::Object(map));
    }
    if let Ok(list) = obj.cast::<PyList>() {
        let mut arr = Vec::with_capacity(list.len());
        for item in list.iter() {
            arr.push(py_to_json(&item)?);
        }
        return Ok(Value::Array(arr));
    }
    if let Ok(seq) = obj.extract::<Vec<Bound<'_, PyAny>>>() {
        let mut arr = Vec::with_capacity(seq.len());
        for item in &seq {
            arr.push(py_to_json(item)?);
        }
        return Ok(Value::Array(arr));
    }
    Ok(Value::String(obj.str()?.to_string()))
}

pub fn py_dict_to_json_map(dict: &Bound<'_, PyDict>) -> PyResult<Map<String, Value>> {
    let mut map = Map::new();
    for (k, v) in dict.iter() {
        let ks: String = k.extract()?;
        map.insert(ks, py_to_json(&v)?);
    }
    Ok(map)
}

pub fn py_dict_to_btree_json(dict: &Bound<'_, PyDict>) -> PyResult<BTreeMap<String, Value>> {
    let mut map = BTreeMap::new();
    for (k, v) in dict.iter() {
        let ks: String = k.extract()?;
        map.insert(ks, py_to_json(&v)?);
    }
    Ok(map)
}

pub fn py_dict_to_str_map(dict: &Bound<'_, PyDict>) -> PyResult<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for (k, v) in dict.iter() {
        let ks: String = k.extract()?;
        let vs: String = if v.is_none() {
            String::new()
        } else if let Ok(s) = v.extract::<String>() {
            s
        } else {
            v.str()?.to_string()
        };
        map.insert(ks, vs);
    }
    Ok(map)
}

pub fn json_map_to_py_dict<'py>(py: Python<'py>, map: &Map<String, Value>) -> PyResult<Bound<'py, PyDict>> {
    let dict = PyDict::new(py);
    for (k, v) in map {
        dict.set_item(k, json_to_py(py, v)?)?;
    }
    Ok(dict)
}
