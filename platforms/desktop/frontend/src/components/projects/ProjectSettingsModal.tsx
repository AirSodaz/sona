import { FolderOpen, Zap } from 'lucide-react';
import type React from 'react';
import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { LANGUAGE_OPTIONS } from '../../constants/languages';
import { openDialog } from '../../services/tauri/platform/dialog';
import { useConfigStore } from '../../stores/configStore';
import type { ProjectPipelineConfig, ProjectRecord } from '../../types/project';
import { DEFAULT_PROJECT_PIPELINE } from '../../types/project';
import { getLocalizedLanguageName } from '../../utils/languageUtils';
import { coercePolishPresetId, getPolishPresetOptions } from '../../utils/polishPresets';
import { getSummaryTemplateOptions } from '../../utils/summaryTemplates';
import { getTermsForProject, parseYamlDictionary } from '../../utils/yamlDictionaryParser';
import { Dropdown, type DropdownOption } from '../Dropdown';
import { IconPicker } from '../IconPicker';
import { FolderIcon } from '../Icons';
import { Modal } from '../Modal';
import { Switch } from '../Switch';
import { Button, IconButton } from '../ui/Button';

const EXPORT_FORMAT_OPTIONS: DropdownOption[] = [
  { value: 'txt', label: 'TXT' },
  { value: 'srt', label: 'SRT' },
  { value: 'vtt', label: 'VTT' },
  { value: 'json', label: 'JSON' },
  { value: 'docx', label: 'DOCX' },
];
interface ProjectSettingsModalProps {
  isOpen: boolean;
  project: ProjectRecord | null;
  draftName: string;
  draftDescription: string;
  draftIcon: string;
  draftColor: string;
  draftPipeline?: ProjectRecord['pipeline'];
  onClose: () => void;
  onSave: () => void;
  onDelete: () => void;
  disableDelete?: boolean;
  deleteDisabledReason?: string;
  onNameChange: (value: string) => void;
  onDescriptionChange: (value: string) => void;
  onIconChange: (value: string) => void;
  onColorChange: (value: string) => void;
  onPipelineChange?: (value: ProjectRecord['pipeline']) => void;
}

export function ProjectSettingsModal({
  isOpen,
  project,
  draftName,
  draftDescription,
  draftIcon,
  draftColor,
  onClose,
  onSave,
  onDelete,
  disableDelete = false,
  deleteDisabledReason,
  onNameChange,
  onDescriptionChange,
  onIconChange,
  onColorChange,
  draftPipeline,
  onPipelineChange,
}: ProjectSettingsModalProps): React.JSX.Element | null {
  const { t, i18n } = useTranslation();
  const config = useConfigStore((state) => state.config);
  const dictionaryContent = config.dictionaryContent || '';
  const parsedDictionary = useMemo(
    () => parseYamlDictionary(dictionaryContent),
    [dictionaryContent]
  );
  const projectTermsCount = useMemo(() => {
    if (!project) return 0;
    const terms = getTermsForProject(parsedDictionary, project.id, project.name);
    return terms.hotwords.length + terms.replacements.length;
  }, [parsedDictionary, project]);
  const speakerProfiles = config.speakerProfiles || [];
  const projectSpeakersCount = useMemo(() => {
    if (!project) return 0;
    return speakerProfiles.filter(
      (profile) =>
        profile.enabled &&
        ((profile.scope ?? 'global') === 'global' || profile.projectIds?.includes(project.id))
    ).length;
  }, [speakerProfiles, project]);
  const polishPresetOptions = useMemo(() => getPolishPresetOptions(undefined, t), [t]);
  const summaryTemplateOptions = useMemo(() => getSummaryTemplateOptions(undefined, t), [t]);
  const languageOptions = useMemo(
    () =>
      LANGUAGE_OPTIONS.map((language) => ({
        value: language.code,
        label: getLocalizedLanguageName(language.code, i18n?.language || 'zh'),
      })),
    [i18n?.language]
  );

  if (!isOpen || !project) {
    return null;
  }

  const pipeline: ProjectPipelineConfig = draftPipeline ?? { ...DEFAULT_PROJECT_PIPELINE };

  const updatePipeline = (patch: Partial<ProjectPipelineConfig>) => {
    onPipelineChange?.({ ...pipeline, ...patch });
  };

  const handleBrowseExportDir = async () => {
    const selected = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: pipeline.exportDirectory || undefined,
    });
    if (selected && typeof selected === 'string') {
      updatePipeline({ exportDirectory: selected });
    }
  };

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={
        <div>
          <span
            style={{ fontSize: '1.125rem', fontWeight: 600, color: 'var(--color-text-primary)' }}
          >
            {t('projects.project_settings_title', { defaultValue: 'Project settings' })}
          </span>
          <p
            style={{
              fontSize: '0.8125rem',
              color: 'var(--color-text-secondary)',
              margin: '4px 0 0 0',
              fontWeight: 400,
            }}
          >
            {t('projects.project_settings_hint', {
              defaultValue: 'Configure project details and its deterministic processing pipeline.',
            })}
          </p>
        </div>
      }
      size="lg"
      footer={
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            width: '100%',
            gap: '12px',
          }}
        >
          <Button
            tier="secondary"
            tone="danger"
            disabled={disableDelete}
            tooltip={disableDelete && deleteDisabledReason ? deleteDisabledReason : undefined}
            onClick={() => void onDelete()}
          >
            {t('projects.delete_project', { defaultValue: 'Delete Project' })}
          </Button>
          <div
            style={{
              display: 'flex',
              gap: 'var(--spacing-sm)',
              flexWrap: 'wrap',
              justifyContent: 'flex-end',
            }}
          >
            <Button tier="secondary" onClick={onClose}>
              {t('common.cancel', { defaultValue: 'Cancel' })}
            </Button>
            <Button tier="primary" onClick={() => void onSave()}>
              {t('common.save', { defaultValue: 'Save' })}
            </Button>
          </div>
        </div>
      }
    >
      <div
        className="settings-content-scroll"
        style={{ display: 'flex', flexDirection: 'column', gap: 'var(--spacing-lg)' }}
      >
        {/* Basic Info */}
        <div className="projects-field">
          <label htmlFor="project-settings-name">
            {t('projects.project_name', { defaultValue: 'Project name' })}
          </label>
          <div style={{ display: 'flex', gap: 'var(--spacing-sm)' }}>
            <IconPicker
              icon={draftIcon}
              onChange={onIconChange}
              defaultIcon={<FolderIcon />}
              color={draftColor}
              onColorChange={onColorChange}
            />
            <input
              id="project-settings-name"
              type="text"
              className="settings-input"
              style={{ flex: 1 }}
              value={draftName}
              onChange={(event) => onNameChange(event.target.value)}
              placeholder={t('projects.new_project_name', { defaultValue: 'Project name' })}
              autoFocus
            />
          </div>
        </div>

        <div className="projects-field">
          <label htmlFor="project-settings-description">
            {t('projects.project_description', { defaultValue: 'Description' })}
          </label>
          <textarea
            id="project-settings-description"
            className="settings-input"
            value={draftDescription}
            onChange={(event) => onDescriptionChange(event.target.value)}
            style={{ minHeight: '60px' }}
          />
        </div>

        {/* Pipeline Configuration */}
        {onPipelineChange && (
          <div className="project-pipeline-section">
            <div className="project-pipeline-toggle">
              <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                <Zap size={15} style={{ color: 'var(--color-brand)' }} />
                {t('projects.pipeline_enable', { defaultValue: 'Enable Project Pipeline' })}
              </span>
              <Switch
                checked={Boolean(pipeline.enabled)}
                onChange={(checked) => updatePipeline({ enabled: checked })}
                aria-label={t('projects.pipeline_enable', {
                  defaultValue: 'Enable Project Pipeline',
                })}
              />
            </div>
            <div
              style={{
                fontSize: '0.8rem',
                color: 'var(--color-text-secondary)',
                marginBottom: '12px',
              }}
            >
              {t('projects.pipeline_hint', {
                defaultValue:
                  'Customize auto-polish, translation language, and summary template for transcripts in this project. When disabled, global vocabulary defaults are used.',
              })}
            </div>
            <div
              className="sona-collapsible"
              data-open={pipeline.enabled ? 'true' : 'false'}
              aria-hidden={!pipeline.enabled || undefined}
              inert={!pipeline.enabled || undefined}
            >
              <div className="sona-collapsible-inner">
                <div className="project-pipeline-options">
                  {/* Auto Polish */}
                  <div className="project-pipeline-item">
                    <div className="project-pipeline-item-header">
                      <Switch
                        checked={Boolean(pipeline.autoPolish)}
                        onChange={(checked) => updatePipeline({ autoPolish: checked })}
                        label={t('automation.auto_polish', { defaultValue: 'Auto Polish' })}
                      />
                    </div>
                    <div
                      className="sona-collapsible"
                      data-open={pipeline.autoPolish ? 'true' : 'false'}
                      aria-hidden={!pipeline.autoPolish || undefined}
                      inert={!pipeline.autoPolish || undefined}
                    >
                      <div className="sona-collapsible-inner">
                        <div className="project-pipeline-item-content">
                          <Dropdown
                            value={coercePolishPresetId(
                              pipeline.polishPresetId,
                              config.polishCustomPresets
                            )}
                            onChange={(value) => updatePipeline({ polishPresetId: value })}
                            options={polishPresetOptions}
                            style={{ width: '100%' }}
                            aria-label={t('automation.auto_polish', {
                              defaultValue: 'Auto Polish',
                            })}
                          />
                          <Dropdown
                            value={String(pipeline.autoPolishFrequency ?? 5)}
                            onChange={(value) =>
                              updatePipeline({ autoPolishFrequency: Number(value) || 5 })
                            }
                            options={[
                              {
                                value: '3',
                                label: t('polish.every_n_segments', {
                                  count: 3,
                                  defaultValue: 'Every 3 segments',
                                }),
                              },
                              {
                                value: '5',
                                label: t('polish.every_n_segments', {
                                  count: 5,
                                  defaultValue: 'Every 5 segments',
                                }),
                              },
                              {
                                value: '10',
                                label: t('polish.every_n_segments', {
                                  count: 10,
                                  defaultValue: 'Every 10 segments',
                                }),
                              },
                              {
                                value: '15',
                                label: t('polish.every_n_segments', {
                                  count: 15,
                                  defaultValue: 'Every 15 segments',
                                }),
                              },
                            ]}
                            style={{ width: '100%', marginTop: '8px' }}
                            aria-label={t('settings.polish_auto_frequency_title', {
                              defaultValue: 'Live Recording Polish Frequency',
                            })}
                          />
                        </div>
                      </div>
                    </div>
                  </div>

                  {/* Auto Translate */}
                  <div className="project-pipeline-item">
                    <div className="project-pipeline-item-header">
                      <Switch
                        checked={Boolean(pipeline.autoTranslate)}
                        onChange={(checked) => updatePipeline({ autoTranslate: checked })}
                        label={t('automation.auto_translate', { defaultValue: 'Auto Translate' })}
                      />
                    </div>
                    <div
                      className="sona-collapsible"
                      data-open={pipeline.autoTranslate ? 'true' : 'false'}
                      aria-hidden={!pipeline.autoTranslate || undefined}
                      inert={!pipeline.autoTranslate || undefined}
                    >
                      <div className="sona-collapsible-inner">
                        <div className="project-pipeline-item-content">
                          <Dropdown
                            value={pipeline.targetLanguage || 'en'}
                            onChange={(value) => updatePipeline({ targetLanguage: value })}
                            options={languageOptions}
                            style={{ width: '100%' }}
                            aria-label={t('automation.auto_translate', {
                              defaultValue: 'Auto Translate',
                            })}
                          />
                        </div>
                      </div>
                    </div>
                  </div>

                  {/* Auto Summary */}
                  <div className="project-pipeline-item">
                    <div className="project-pipeline-item-header">
                      <Switch
                        checked={Boolean(pipeline.autoSummary)}
                        onChange={(checked) => updatePipeline({ autoSummary: checked })}
                        label={t('automation.auto_summary', { defaultValue: 'Auto Summary' })}
                      />
                    </div>
                    <div
                      className="sona-collapsible"
                      data-open={pipeline.autoSummary ? 'true' : 'false'}
                      aria-hidden={!pipeline.autoSummary || undefined}
                      inert={!pipeline.autoSummary || undefined}
                    >
                      <div className="sona-collapsible-inner">
                        <div className="project-pipeline-item-content">
                          <Dropdown
                            value={pipeline.summaryTemplateId || 'general'}
                            onChange={(value) => updatePipeline({ summaryTemplateId: value })}
                            options={summaryTemplateOptions}
                            style={{ width: '100%' }}
                            aria-label={t('automation.auto_summary', {
                              defaultValue: 'Auto Summary',
                            })}
                          />
                        </div>
                      </div>
                    </div>
                  </div>

                  {/* Auto Export */}
                  <div className="project-pipeline-item">
                    <div className="project-pipeline-item-header">
                      <Switch
                        checked={Boolean(pipeline.autoExport)}
                        onChange={(checked) => updatePipeline({ autoExport: checked })}
                        label={t('automation.auto_export', { defaultValue: 'Auto Export' })}
                      />
                    </div>
                    <div
                      className="sona-collapsible"
                      data-open={pipeline.autoExport ? 'true' : 'false'}
                      aria-hidden={!pipeline.autoExport || undefined}
                      inert={!pipeline.autoExport || undefined}
                    >
                      <div className="sona-collapsible-inner">
                        <div
                          className="project-pipeline-item-content"
                          style={{ flexDirection: 'column', gap: 6 }}
                        >
                          <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                            <div style={{ width: 110, flexShrink: 0 }}>
                              <Dropdown
                                value={pipeline.exportFormat || 'txt'}
                                onChange={(value) =>
                                  updatePipeline({
                                    exportFormat: value as ProjectPipelineConfig['exportFormat'],
                                  })
                                }
                                options={EXPORT_FORMAT_OPTIONS}
                                style={{ width: '100%' }}
                                aria-label={t('automation.export_format', {
                                  defaultValue: 'Export Format',
                                })}
                              />
                            </div>
                            <input
                              type="text"
                              className="settings-input"
                              value={pipeline.exportDirectory || ''}
                              onChange={(e) => updatePipeline({ exportDirectory: e.target.value })}
                              placeholder={t('automation.output_directory_placeholder', {
                                defaultValue: 'Export directory',
                              })}
                              style={{ flex: 1 }}
                            />
                            <IconButton
                              tier="secondary"
                              size="sm"
                              icon={<FolderOpen size={14} />}
                              onClick={() => void handleBrowseExportDir()}
                              aria-label={t('settings.browse', { defaultValue: 'Browse' })}
                            />
                          </div>
                        </div>
                      </div>
                    </div>
                  </div>

                  {/* Unified Dictionary Integration */}
                  <div
                    className="project-pipeline-item"
                    style={{ flexDirection: 'column', alignItems: 'stretch' }}
                  >
                    <div
                      style={{
                        display: 'flex',
                        justifyContent: 'space-between',
                        alignItems: 'center',
                      }}
                    >
                      <span
                        style={{
                          fontSize: '0.8125rem',
                          fontWeight: 500,
                          color: 'var(--color-text-primary)',
                        }}
                      >
                        {t('projects.pipeline_dictionary_title', {
                          defaultValue: 'Vocabulary & Terms',
                        })}
                      </span>
                      <span style={{ fontSize: '0.75rem', color: 'var(--color-text-muted)' }}>
                        {projectTermsCount}{' '}
                        {t('projects.terms_linked', { defaultValue: 'terms linked' })}
                      </span>
                    </div>
                    <p
                      style={{
                        fontSize: '0.75rem',
                        color: 'var(--color-text-secondary)',
                        margin: '4px 0 0 0',
                      }}
                    >
                      {t('projects.pipeline_dictionary_hint', {
                        defaultValue:
                          'All project terms and replacements are now configured in the Unified Dictionary (Settings > Vocabulary).',
                      })}
                    </p>
                  </div>

                  {/* Speaker Profiles Integration */}
                  <div
                    className="project-pipeline-item"
                    style={{ flexDirection: 'column', alignItems: 'stretch' }}
                  >
                    <div
                      style={{
                        display: 'flex',
                        justifyContent: 'space-between',
                        alignItems: 'center',
                      }}
                    >
                      <span
                        style={{
                          fontSize: '0.8125rem',
                          fontWeight: 500,
                          color: 'var(--color-text-primary)',
                        }}
                      >
                        {t('projects.pipeline_speakers_title', {
                          defaultValue: 'Speaker Profiles',
                        })}
                      </span>
                      <span style={{ fontSize: '0.75rem', color: 'var(--color-text-muted)' }}>
                        {projectSpeakersCount}{' '}
                        {t('projects.speakers_linked', { defaultValue: 'speakers linked' })}
                      </span>
                    </div>
                    <p
                      style={{
                        fontSize: '0.75rem',
                        color: 'var(--color-text-secondary)',
                        margin: '4px 0 0 0',
                      }}
                    >
                      {t('projects.pipeline_speakers_hint', {
                        defaultValue:
                          'All speaker profiles and project scopes are configured in Settings > Vocabulary > Speaker Profiles.',
                      })}
                    </p>
                  </div>
                </div>
              </div>
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}
