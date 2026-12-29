import type React from 'react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useAnimatedPresence } from '../hooks/useAnimatedPresence';
import { SearchInput } from './ui/SearchInput';

function InboxIcon(props?: React.SVGProps<SVGSVGElement>): React.JSX.Element {
  return (
    <svg
      aria-hidden="true"
      width="14"
      height="14"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      {...props}
    >
      <path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11Z" />
      <polyline points="22 12 16 12 14 15 10 15 8 12 2 12" />
    </svg>
  );
}

function ChevronDownIcon(props?: React.SVGProps<SVGSVGElement>): React.JSX.Element {
  return (
    <svg
      aria-hidden="true"
      width="14"
      height="14"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      {...props}
    >
      <polyline points="6 9 12 15 18 9" />
    </svg>
  );
}

function CheckIcon(props?: React.SVGProps<SVGSVGElement>): React.JSX.Element {
  return (
    <svg
      aria-hidden="true"
      width="14"
      height="14"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      {...props}
    >
      <polyline points="20 6 9 17 4 12" />
    </svg>
  );
}

function PlusIcon(props?: React.SVGProps<SVGSVGElement>): React.JSX.Element {
  return (
    <svg
      aria-hidden="true"
      width="14"
      height="14"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      {...props}
    >
      <line x1="12" y1="5" x2="12" y2="19" />
      <line x1="5" y1="12" x2="19" y2="12" />
    </svg>
  );
}

function ZapIcon(props?: React.SVGProps<SVGSVGElement>): React.JSX.Element {
  return (
    <svg
      aria-hidden="true"
      width="12"
      height="12"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      {...props}
    >
      <polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2" />
    </svg>
  );
}

import { DEFAULT_PROJECT_COLOR } from '../constants/colors';
import { useHistoryStore } from '../stores/historyStore';
import { useProjectStore } from '../stores/projectStore';
import { useTranscriptRuntimeStore } from '../stores/transcriptRuntimeStore';
import { useTranscriptStore } from '../stores/transcriptStore';
import type { ProjectRecord } from '../types/project';
import { ProjectCreateModal } from './projects/ProjectCreateModal';
import { ProjectVisual } from './projects/ProjectVisual';

type Props = { onOpenProjects: () => void };

export function ProjectSelectorDropdown({ onOpenProjects }: Props): React.JSX.Element {
  const { t } = useTranslation();
  const projectsValue = useProjectStore((state) => state.projects);
  const projects: ProjectRecord[] = projectsValue ?? [];
  const activeProjectId = useProjectStore((state) => state.activeProjectId) ?? null;
  const setActiveProjectId =
    useProjectStore((state) => state.setActiveProjectId) ?? (async () => undefined);
  const createProject = useProjectStore((state) => state.createProject) ?? (async () => null);
  const historyItems = useHistoryStore((state) => state.items);

  const isRecording = useTranscriptRuntimeStore((state) => state.isRecording);
  const recordingSessionId = useTranscriptStore((state) => state.recordingSessionId);
  const [open, setOpen] = useState(false);
  const { isRendered: isPopoverRendered, isClosing: isPopoverClosing } = useAnimatedPresence(
    open,
    110
  );
  const [query, setQuery] = useState('');
  const [index, setIndex] = useState(0);
  const [createOpen, setCreateOpen] = useState(false);
  const [createName, setCreateName] = useState('');
  const [createDescription, setCreateDescription] = useState('');
  const [createColor, setCreateColor] = useState<string>(DEFAULT_PROJECT_COLOR);
  const [createIcon, setCreateIcon] = useState('');
  const ref = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);

  const countInbox = historyItems.filter(
    (i) => !i.deletedAt && !i.projectId && !(isRecording && recordingSessionId === i.id)
  ).length;
  const projectCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const item of historyItems) {
      if (!item.deletedAt && item.projectId && !(isRecording && recordingSessionId === item.id)) {
        map.set(item.projectId, (map.get(item.projectId) || 0) + 1);
      }
    }
    return map;
  }, [historyItems, isRecording, recordingSessionId]);

  const active = projects.find((project) => project.id === activeProjectId) ?? null;
  const filtered = useMemo(
    () =>
      projects.filter((project) => project.name.toLowerCase().includes(query.trim().toLowerCase())),
    [projects, query]
  );
  const options = [null, ...filtered.map((project) => project.id)];

  useEffect(() => {
    const close = (event: MouseEvent) => {
      if (!ref.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', close);
    return () => document.removeEventListener('mousedown', close);
  }, []);

  const choose = (id: string | null) => {
    void setActiveProjectId(id);
    setOpen(false);
    setQuery('');
  };

  const title = active?.name ?? t('projects.inbox', { defaultValue: 'Inbox' });

  return (
    <>
      <div className="project-selector" ref={ref}>
        <button
          ref={triggerRef}
          type="button"
          className="project-selector-trigger"
          onClick={() => setOpen((value) => !value)}
          aria-haspopup="listbox"
          aria-expanded={open}
        >
          {active ? (
            <ProjectVisual icon={active.icon} color={active.color} size="xs" />
          ) : (
            <InboxIcon width={14} height={14} />
          )}
          <span>{title}</span>
          {active?.pipeline?.enabled && (
            <ZapIcon
              aria-label={t('projects.pipeline_enabled', { defaultValue: 'Pipeline enabled' })}
            />
          )}
          <ChevronDownIcon
            width={14}
            height={14}
            className={`project-selector-chevron ${open ? 'is-open' : ''}`.trim()}
          />
        </button>

        {isPopoverRendered && (
          <div
            className="project-selector-popover sona-popover-motion"
            data-origin="top-left"
            data-closing={isPopoverClosing ? 'true' : undefined}
            aria-hidden={isPopoverClosing ? 'true' : undefined}
            inert={isPopoverClosing || undefined}
            role="listbox"
            tabIndex={0}
            onKeyDown={(event) => {
              if (event.key === 'Escape') {
                setOpen(false);
                triggerRef.current?.focus({ preventScroll: true });
              }
              if (event.key === 'ArrowDown') {
                event.preventDefault();
                setIndex((value) => Math.min(value + 1, options.length - 1));
              }
              if (event.key === 'ArrowUp') {
                event.preventDefault();
                setIndex((value) => Math.max(value - 1, 0));
              }
              if (event.key === 'Enter' && event.target instanceof HTMLInputElement) {
                choose(options[index]);
              }
            }}
          >
            <div className="project-selector-search">
              <SearchInput
                autoFocus
                size="sm"
                value={query}
                onValueChange={(value) => {
                  setQuery(value);
                  setIndex(0);
                }}
                placeholder={t('projects.search_projects', { defaultValue: 'Search projects...' })}
                aria-label={t('projects.search_projects', { defaultValue: 'Search projects...' })}
                clearLabel={t('common.clear_search', { defaultValue: 'Clear search' })}
              />
            </div>

            <button
              type="button"
              className={`project-selector-option ${activeProjectId === null ? 'active' : ''}`}
              onClick={() => choose(null)}
            >
              <InboxIcon width={14} height={14} />
              <span>{t('projects.inbox', { defaultValue: 'Inbox' })}</span>
              {activeProjectId === null && (
                <CheckIcon
                  className="project-selector-check"
                  width={14}
                  height={14}
                  aria-hidden="true"
                />
              )}
              <span className="project-selector-count">{countInbox}</span>
            </button>

            {filtered.map((project) => (
              <button
                type="button"
                role="option"
                key={project.id}
                className={`project-selector-option ${activeProjectId === project.id ? 'active' : ''}`}
                onClick={() => choose(project.id)}
              >
                <ProjectVisual icon={project.icon} color={project.color} size="xs" />
                <span>{project.name}</span>
                {project.pipeline?.enabled && <ZapIcon />}
                {activeProjectId === project.id && (
                  <CheckIcon
                    className="project-selector-check"
                    width={14}
                    height={14}
                    aria-hidden="true"
                  />
                )}
                <span className="project-selector-count">{projectCounts.get(project.id) || 0}</span>
              </button>
            ))}

            {query.trim() && filtered.length === 0 && (
              <div className="project-selector-empty">
                {t('common.no_results', { defaultValue: 'No matching options' })}
              </div>
            )}

            <div className="project-selector-footer">
              <button
                type="button"
                onClick={() => {
                  setOpen(false);
                  setQuery('');
                  setCreateName('');
                  setCreateDescription('');
                  setCreateColor(DEFAULT_PROJECT_COLOR);
                  setCreateIcon('');
                  setCreateOpen(true);
                }}
              >
                <PlusIcon width={13} height={13} />
                <span>{t('projects.new_project_button', { defaultValue: 'New Project' })}</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setOpen(false);
                  setQuery('');
                  onOpenProjects();
                }}
              >
                <span>
                  {t('projects.open_projects_center', { defaultValue: 'Open Project Center' })}
                </span>
              </button>
            </div>
          </div>
        )}
      </div>

      <ProjectCreateModal
        isOpen={createOpen}
        name={createName}
        description={createDescription}
        color={createColor}
        icon={createIcon}
        onNameChange={setCreateName}
        onDescriptionChange={setCreateDescription}
        onColorChange={setCreateColor}
        onIconChange={setCreateIcon}
        onClose={() => setCreateOpen(false)}
        onCreate={async () => {
          const project = await createProject({
            name: createName,
            description: createDescription,
            color: createColor,
            icon: createIcon,
          });
          if (project) {
            await setActiveProjectId(project.id);
          }
          setCreateColor(DEFAULT_PROJECT_COLOR);
          setCreateIcon('');
          setCreateOpen(false);
        }}
      />
    </>
  );
}
