import { useMemo, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  Add01Icon,
  CodeIcon,
  Copy01Icon,
  Delete02Icon,
  PlayIcon,
} from "@hugeicons/core-free-icons";
import { Button, IconButton, SubtleButton } from "@/components/ui/button";
import { RonaCheckbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { SegmentedControl } from "@/components/ui/inspector-controls";
import { RonaSelect } from "@/components/ui/select";
import { RonaSwitch } from "@/components/ui/switch";
import {
  AI_ENDPOINT_PRESETS,
  AI_TEMPLATE_VARS,
  formatJsonTemplate,
  validateJsonTemplate,
  type AiCapabilitySlot,
} from "@/lib/ai-endpoint-presets";
import type {
  HttpBodyMode,
  HttpEndpointSpec,
  HttpKeyValue,
  HttpPollingSpec,
  HttpPreUploadSpec,
} from "@/lib/rona-types";
import { cn } from "@/lib/utils";

type SubTabId = "params" | "body" | "headers" | "mapping" | "vars";

const HTTP_METHODS = [
  { value: "POST", label: "POST" },
  { value: "GET", label: "GET" },
  { value: "PUT", label: "PUT" },
  { value: "PATCH", label: "PATCH" },
  { value: "DELETE", label: "DELETE" },
];

const BODY_MODES: Array<{ value: HttpBodyMode; label: string }> = [
  { value: "json", label: "JSON" },
  { value: "multipart", label: "Multipart Form" },
  { value: "binary", label: "Binary / Raw" },
  { value: "none", label: "None" },
];

/**
 * Editor kode JSON dengan nomor baris, badge status `Valid` / error, dan tombol `Format` ber-ikon.
 */
function JsonCodeField({
  label,
  value,
  onChange,
  rows = 6,
}: {
  label: string;
  value: string;
  onChange: (next: string) => void;
  rows?: number;
}) {
  const validation = useMemo(() => validateJsonTemplate(value), [value]);
  const lineCount = Math.max(rows, value.split("\n").length);

  return (
    <div className="space-y-1.5">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[11.5px] font-normal text-[#a1a1aa]">{label}</span>
        <div className="flex items-center gap-1.5">
          <span
            className={cn(
              "text-[11px] font-medium",
              validation.valid ? "text-[#4ade80]" : "text-[#f87171]"
            )}
            title={validation.error}
          >
            {validation.valid ? "Valid" : "Invalid"}
          </span>
          <SubtleButton
            onClick={() => {
              const pretty = formatJsonTemplate(value);
              if (pretty !== null) onChange(pretty);
            }}
            className="h-[22px] gap-1 px-2 text-[10.5px]"
          >
            <HugeiconsIcon icon={CodeIcon} size={11} strokeWidth={1.8} />
            <span>Format</span>
          </SubtleButton>
        </div>
      </div>

      <div className="flex overflow-hidden rounded-[7px] border border-[#24242d] bg-[#111115] focus-within:border-[#3f3f4c]">
        <div
          aria-hidden
          className="flex shrink-0 flex-col border-r border-[#1f1f27] bg-[#141419] px-2 py-2 text-right font-mono text-[11px] leading-[18px] text-[#52525b] select-none"
        >
          {Array.from({ length: lineCount }, (_, idx) => (
            <span key={idx}>{idx + 1}</span>
          ))}
        </div>
        <textarea
          value={value}
          rows={rows}
          spellCheck={false}
          onChange={(e) => onChange(e.target.value)}
          className="no-scrollbar min-w-0 flex-1 resize-y bg-transparent px-2.5 py-2 font-mono text-[11.5px] leading-[18px] text-[#e4e4e7] placeholder-[#52525b] focus:outline-none"
        />
      </div>
      {!validation.valid && validation.error && (
        <p className="text-[10px] leading-snug text-[#f87171]">{validation.error}</p>
      )}
    </div>
  );
}

/**
 * Tabel Key-Value seragam untuk Params, Headers, dan Multipart Form.
 */
function KeyValueList({
  items,
  keyPlaceholder,
  valuePlaceholder,
  addLabel,
  onChange,
}: {
  items: HttpKeyValue[];
  keyPlaceholder: string;
  valuePlaceholder: string;
  addLabel: string;
  onChange: (next: HttpKeyValue[]) => void;
}) {
  const updateAt = (index: number, patch: Partial<HttpKeyValue>) => {
    onChange(items.map((item, i) => (i === index ? { ...item, ...patch } : item)));
  };

  return (
    <div className="space-y-1.5">
      {items.length === 0 ? (
        <div className="rounded-[6px] border border-dashed border-[#26262f] bg-[#121216] px-2.5 py-2 text-[11px] text-[#71717a]">
          Belum ada entri. Klik tombol di bawah untuk menambahkan.
        </div>
      ) : (
        <div className="space-y-1">
          {items.map((item, idx) => (
            <div key={idx} className="flex items-center gap-1">
              <RonaCheckbox
                checked={item.enabled}
                onCheckedChange={(checked) => updateAt(idx, { enabled: checked })}
              />
              <Input
                value={item.key}
                spellCheck={false}
                placeholder={keyPlaceholder}
                onChange={(e) => updateAt(idx, { key: e.target.value })}
                className="min-w-0 flex-1 font-mono text-[11px]"
              />
              <Input
                value={item.value}
                spellCheck={false}
                placeholder={valuePlaceholder}
                onChange={(e) => updateAt(idx, { value: e.target.value })}
                className="min-w-0 flex-1 font-mono text-[11px]"
              />
              <IconButton
                title="Hapus baris"
                onClick={() => onChange(items.filter((_, i) => i !== idx))}
                className="h-[26px] w-[24px] shrink-0 text-[#71717a] hover:text-[#f87171]"
              >
                <HugeiconsIcon icon={Delete02Icon} size={12} strokeWidth={1.8} />
              </IconButton>
            </div>
          ))}
        </div>
      )}
      <SubtleButton
        onClick={() => onChange([...items, { enabled: true, key: "", value: "" }])}
        className="h-[26px] gap-1 px-2 text-[11px]"
      >
        <HugeiconsIcon icon={Add01Icon} size={11} strokeWidth={2} />
        <span>{addLabel}</span>
      </SubtleButton>
    </div>
  );
}

/**
 * Editor blok request tunggal (dipakai oleh Request Utama, Pre-Upload, dan Async Polling).
 */
function RequestStageEditor({
  stage,
  mappingLabel,
  slot,
  showVarsTab = true,
  onChange,
}: {
  stage: {
    method: string;
    endpoint_path: string;
    query_params: HttpKeyValue[];
    headers: HttpKeyValue[];
    body_mode: HttpBodyMode;
    multipart_fields: HttpKeyValue[];
    raw_body: string;
    body_json: string;
    response_mapping: string;
  };
  mappingLabel: string;
  slot: AiCapabilitySlot;
  showVarsTab?: boolean;
  onChange: (patch: Partial<typeof stage>) => void;
}) {
  const [subTab, setSubTab] = useState<SubTabId>("body");
  const [copiedToken, setCopiedToken] = useState<string | null>(null);

  const tabs: Array<{ value: SubTabId; label: string }> = showVarsTab
    ? [
        { value: "params", label: "Params" },
        { value: "body", label: "Body" },
        { value: "headers", label: "Headers" },
        { value: "mapping", label: "Mapping" },
        { value: "vars", label: "Vars" },
      ]
    : [
        { value: "params", label: "Params" },
        { value: "body", label: "Body" },
        { value: "headers", label: "Headers" },
        { value: "mapping", label: "Mapping" },
      ];

  const vars = AI_TEMPLATE_VARS[slot] ?? [];

  return (
    <div className="space-y-2.5">
      {/* Method + Path */}
      <div className="space-y-1">
        <span className="text-[11px] font-normal text-[#a1a1aa]">Request</span>
        <div className="flex items-center gap-1.5">
          <div className="w-[82px] shrink-0">
            <RonaSelect
              value={stage.method || "POST"}
              options={HTTP_METHODS}
              onChange={(m) => onChange({ method: m })}
            />
          </div>
          <Input
            value={stage.endpoint_path}
            spellCheck={false}
            placeholder="/chat/completions"
            onChange={(e) => onChange({ endpoint_path: e.target.value })}
            className="min-w-0 flex-1 font-mono text-[11.5px]"
          />
        </div>
      </div>

      {/* Sub-tab pill bar seragam */}
      <SegmentedControl
        value={subTab}
        options={tabs}
        onChange={setSubTab}
      />

      {/* Isi Sub-tab */}
      {subTab === "params" && (
        <KeyValueList
          items={stage.query_params}
          keyPlaceholder="param"
          valuePlaceholder="nilai / {{var}}"
          addLabel="Tambah Param"
          onChange={(next) => onChange({ query_params: next })}
        />
      )}

      {subTab === "body" && (
        <div className="space-y-2">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11.5px] text-[#a1a1aa]">Mode Body</span>
            <div className="w-[146px]">
              <RonaSelect
                value={stage.body_mode}
                options={BODY_MODES}
                onChange={(mode) => onChange({ body_mode: mode as HttpBodyMode })}
              />
            </div>
          </div>

          {stage.body_mode === "json" && (
            <JsonCodeField
              label="JSON Body"
              value={stage.body_json}
              onChange={(next) => onChange({ body_json: next })}
            />
          )}

          {stage.body_mode === "multipart" && (
            <KeyValueList
              items={stage.multipart_fields}
              keyPlaceholder="field (mis. file)"
              valuePlaceholder="{{audio}}"
              addLabel="Tambah Field"
              onChange={(next) => onChange({ multipart_fields: next })}
            />
          )}

          {stage.body_mode === "binary" && (
            <div className="space-y-1">
              <span className="text-[11px] text-[#a1a1aa]">Raw / Binary Payload</span>
              <Input
                value={stage.raw_body}
                spellCheck={false}
                placeholder="{{audio}}"
                onChange={(e) => onChange({ raw_body: e.target.value })}
                className="font-mono text-[11.5px]"
              />
            </div>
          )}

          {stage.body_mode === "none" && (
            <p className="text-[11px] text-[#71717a]">Request dikirim tanpa payload body.</p>
          )}
        </div>
      )}

      {subTab === "headers" && (
        <KeyValueList
          items={stage.headers}
          keyPlaceholder="Authorization"
          valuePlaceholder="Bearer {{api_key}}"
          addLabel="Tambah Header"
          onChange={(next) => onChange({ headers: next })}
        />
      )}

      {subTab === "mapping" && (
        <JsonCodeField
          label={mappingLabel}
          value={stage.response_mapping}
          rows={5}
          onChange={(next) => onChange({ response_mapping: next })}
        />
      )}

      {subTab === "vars" && (
        <div className="space-y-1">
          {vars.map((v) => (
            <div
              key={v.token}
              className="flex items-center justify-between gap-2 rounded-[6px] border border-[#22222a] bg-[#131318] px-2 py-1.5"
            >
              <div className="min-w-0">
                <div className="font-mono text-[11px] text-[#fafafa]">{v.token}</div>
                <div className="truncate text-[10px] text-[#8a8a93]">{v.description}</div>
              </div>
              <SubtleButton
                onClick={() => {
                  void navigator.clipboard?.writeText(v.token).catch(() => {});
                  setCopiedToken(v.token);
                  window.setTimeout(() => setCopiedToken(null), 1200);
                }}
                className="h-[22px] shrink-0 gap-1 px-1.5 text-[10px]"
              >
                <HugeiconsIcon icon={Copy01Icon} size={10} strokeWidth={1.8} />
                <span>{copiedToken === v.token ? "Disalin" : "Salin"}</span>
              </SubtleButton>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

export interface HttpEndpointEditorProps {
  slot: AiCapabilitySlot;
  spec: HttpEndpointSpec;
  onChange: (next: HttpEndpointSpec) => void;
  onTestConnection?: () => void;
  testingConnection?: boolean;
}

/**
 * Editor HttpEndpointSpec deklaratif penuh ala `crates/rona-app/src/views/settings_view.rs`.
 */
export function HttpEndpointEditor({
  slot,
  spec,
  onChange,
  onTestConnection,
  testingConnection = false,
}: HttpEndpointEditorProps) {
  const presets = AI_ENDPOINT_PRESETS[slot] ?? [];
  const [selectedPreset, setSelectedPreset] = useState(presets[0]?.id ?? "");

  const updatePreUpload = (patch: Partial<HttpPreUploadSpec>) => {
    onChange({
      ...spec,
      pre_upload: { ...spec.pre_upload, ...patch },
    });
  };

  const updatePolling = (patch: Partial<HttpPollingSpec>) => {
    onChange({
      ...spec,
      polling: { ...spec.polling, ...patch },
    });
  };

  return (
    <div className="space-y-3 pt-1">
      {presets.length > 0 && (
        <div className="flex items-center justify-between gap-2">
          <span className="text-[11.5px] text-[#a1a1aa]">Preset</span>
          <div className="w-[152px]">
            <RonaSelect
              value={selectedPreset}
              options={presets.map((p) => ({ value: p.id, label: p.label }))}
              onChange={(pid) => {
                setSelectedPreset(pid);
                const found = presets.find((p) => p.id === pid);
                if (found) onChange(found.build());
              }}
            />
          </div>
        </div>
      )}

      <RequestStageEditor
        stage={spec}
        mappingLabel="Response Mapping (JSON)"
        slot={slot}
        showVarsTab
        onChange={(patch) => onChange({ ...spec, ...patch })}
      />

      <div className="space-y-2 border-t border-[#1f1f26] pt-2.5">
        <div className="flex items-center justify-between gap-2">
          <span className="text-[11.5px] text-[#d4d4d8]">Pre-Upload Request</span>
          <RonaSwitch
            checked={Boolean(spec.pre_upload?.enabled)}
            onCheckedChange={(enabled) => updatePreUpload({ enabled })}
          />
        </div>
        {spec.pre_upload?.enabled && (
          <div className="rounded-[7px] border border-[#23232c] bg-[#131318] p-2.5">
            <RequestStageEditor
              stage={spec.pre_upload}
              mappingLabel="Output Variable Mapping (JSON)"
              slot={slot}
              showVarsTab={false}
              onChange={(patch) => updatePreUpload(patch)}
            />
          </div>
        )}
      </div>

      <div className="space-y-2 border-t border-[#1f1f26] pt-2.5">
        <div className="flex items-center justify-between gap-2">
          <span className="text-[11.5px] text-[#d4d4d8]">Async Polling</span>
          <RonaSwitch
            checked={Boolean(spec.polling?.enabled)}
            onCheckedChange={(enabled) => updatePolling({ enabled })}
          />
        </div>
        {spec.polling?.enabled && (
          <div className="rounded-[7px] border border-[#23232c] bg-[#131318] p-2.5">
            <RequestStageEditor
              stage={spec.polling}
              mappingLabel="Polling Mapping (JSON)"
              slot={slot}
              showVarsTab={false}
              onChange={(patch) => updatePolling(patch)}
            />
          </div>
        )}
      </div>

      {onTestConnection && (
        <Button
          variant="secondary"
          size="sm"
          disabled={testingConnection}
          onClick={onTestConnection}
          className="h-[32px] w-full justify-center gap-1.5"
        >
          <HugeiconsIcon icon={PlayIcon} size={12} strokeWidth={1.8} />
          <span>{testingConnection ? "Menguji Koneksi..." : "Tes Koneksi"}</span>
        </Button>
      )}
    </div>
  );
}
