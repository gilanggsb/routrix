import type { ComboItem } from '../../../lib/api-client';
import { createActionState, isPending } from '../../dashboard/logic/action-runner';
import {
  aliasEntriesFromRecord,
  aliasSaveKey,
  buildKnownModelSet,
  comboSaveKey,
  deleteAliasAction,
  deleteComboAction,
  deleteSelectedAliasesAction,
  deleteSelectedCombosAction,
  saveAliasAction,
  saveComboAction,
  updateComboStrategyAction,
  type AliasEntry
} from '../logic/models';
import {
  fetchModelsAndCombos,
  type ComboPayload,
  type CustomModelMeta
} from '../services/models-api';

/** Reactive state and CRUD actions for Combos and Model Aliases. */
export class ModelsState {
  aliases = $state<Record<string, string>>({});
  combos = $state<ComboItem[]>([]);
  availableModels = $state<string[]>([]);
  customModels = $state<CustomModelMeta[]>([]);
  private catalogOk = $state(false);
  loading = $state(true);
  ui = $state(createActionState());

  showComboModal = $state(false);
  editingCombo = $state<ComboItem | null>(null);

  showAliasModal = $state(false);
  editingAlias = $state<AliasEntry | null>(null);

  allAliasEntries = $derived(aliasEntriesFromRecord(this.aliases));

  knownModels = $derived(
    this.loading || !this.catalogOk
      ? new Set<string>()
      : buildKnownModelSet({
          models: this.availableModels,
          aliases: this.aliases,
          combos: this.combos,
          customModels: this.customModels
        })
  );

  /** The open alias form is saving. Locks that dialog's close and Save only. */
  aliasSaving = $derived(isPending(this.ui, aliasSaveKey(this.editingAlias?.alias ?? null)));

  /** The open combo form is saving. Locks that dialog's close and Save only. */
  comboSaving = $derived(isPending(this.ui, comboSaveKey(this.editingCombo?.id ?? null)));

  loadAll = async (): Promise<void> => {
    this.loading = true;
    const result = await fetchModelsAndCombos();
    this.loading = false;
    this.aliases = result.aliases;
    this.combos = result.combos;
    this.availableModels = result.models;
    this.customModels = result.customModels;
    this.catalogOk = !result.error;
    if (result.error) this.ui.errorMsg = result.error;
  };

  openCreateCombo = (): void => {
    this.editingCombo = null;
    this.showComboModal = true;
  };

  openEditCombo = (combo: ComboItem): void => {
    this.editingCombo = combo;
    this.showComboModal = true;
  };

  closeComboModal = (): void => {
    this.showComboModal = false;
    this.editingCombo = null;
  };

  openCreateAlias = (): void => {
    this.editingAlias = null;
    this.showAliasModal = true;
  };

  openEditAlias = (entry: AliasEntry): void => {
    this.editingAlias = entry;
    this.showAliasModal = true;
  };

  closeAliasModal = (): void => {
    this.showAliasModal = false;
    this.editingAlias = null;
  };

  saveAlias = async (
    previousAlias: string | null,
    alias: string,
    model: string
  ): Promise<boolean> => {
    const res = await saveAliasAction(this.ui, previousAlias, alias, model, async () => {
      this.closeAliasModal();
      await this.loadAll();
    });
    return res.ok;
  };

  deleteAlias = async (alias: string): Promise<void> => {
    await deleteAliasAction(this.ui, alias, async () => {
      if (this.editingAlias?.alias === alias) {
        this.closeAliasModal();
      }
      await this.loadAll();
    });
  };

  deleteSelectedAliases = async (names: string[]): Promise<void> => {
    await deleteSelectedAliasesAction(this.ui, names, this.loadAll);
  };

  saveCombo = async (payload: ComboPayload): Promise<boolean> => {
    const res = await saveComboAction(this.ui, this.editingCombo?.id ?? null, payload, async () => {
      this.closeComboModal();
      await this.loadAll();
    });
    return res.ok;
  };

  changeComboStrategy = async (combo: ComboItem, nextKind: string): Promise<void> => {
    if (combo.kind === nextKind) return;
    await updateComboStrategyAction(this.ui, combo, nextKind, this.loadAll);
  };

  deleteCombo = async (id: string): Promise<void> => {
    await deleteComboAction(this.ui, id, async () => {
      if (this.editingCombo?.id === id) {
        this.closeComboModal();
      }
      await this.loadAll();
    });
  };

  deleteSelectedCombos = async (ids: string[]): Promise<void> => {
    await deleteSelectedCombosAction(this.ui, ids, this.loadAll);
  };
}
