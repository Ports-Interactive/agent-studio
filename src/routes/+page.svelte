<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import RewindDialog from '$lib/components/RewindDialog.svelte';
  import ImportChats from '$lib/components/ImportChats.svelte';
  import UndoFilesDialog from '$lib/components/UndoFilesDialog.svelte';
  import ShutdownCountdown from '$lib/components/ShutdownCountdown.svelte';
  import { ShutdownWatch } from '$lib/shutdown-watch.svelte';
  import { unfinishedChats, waitingText, type Waiting } from '$lib/shutdown-watch';
  import {
    returnedDraft,
    rewindConversation,
    rewoundMessage,
    sameReturned,
    undoRewind,
  } from '$lib/rewind';
  import { trackMobileViewport } from '$lib/mobileViewport';
  import { trackDrawerSwipe } from '$lib/drawerSwipe';
  import {
    asksTheUser,
    failedReply,
    notificationConversation,
    requestsAttention,
  } from '$lib/notifications';
  import { createFinishedChatTracker, type FinishedChats } from '$lib/finished-chats';
  import { createChangeMarks } from '$lib/change-marks';
  import { createChatSnapshots } from '$lib/chat-snapshots';
  import { peerReplyMessages, type PeerReply } from '$lib/peer-replies';
  import type { BegunReply, SendAnswer, SendAsk } from '$lib/app-sends';
  import { detached, liveField } from '$lib/detached';
  import {
    watchDesktopNotifications,
    watchNotificationView,
    publishNotificationView,
    watchAppUpdates,
    installAppUpdate,
    watchCliUpdates,
    watchSignIns,
    listSignIns,
    submitSignInCode,
    cancelSignIn,
    windowHeartbeat,
    onWindowReloading,
    recordWindowStall,
    recordIpcFallback,
    workingForOthers,
    chatsRunningForOthers,
    type AppUpdateStatus,
    type CliUpdates,
  } from '$lib/transport';
  import {
    rememberStall,
    takeRememberedStall,
    waitingCalls,
    watchAnswers,
    watchIpcFallback,
    type WindowStall,
  } from '$lib/window-answers';
  import { watchWindowHealth } from '$lib/window-health';
  import { signInKey, signInUpdate, type SignInView } from '$lib/sign-in';
  import { restartBlocked } from '$lib/app-updates';
  import { newlyUpdated } from '$lib/cli-updates';
  import { modelMark } from '$lib/model-marks';
  import { placesNames } from '$lib/name-places';
  import { slants } from '$lib/row-ways';
  import {
    ArrowUp,
    ArrowDown,
    ArrowRight,
    ArrowLeft,
    Plus,
    Bot,
    Cpu,
    Brain,
    Plug,
    Settings,
    Power,
    Search,
    ChevronRight,
    SlidersHorizontal,
    RefreshCw,
    MessageCircleQuestionMark,
    CirclePause,
    CircleStop,
    X,
    Pencil,
    Check,
    Laptop,
    CircleAlert,
    MessageCircle,
    FolderSearch,
    Archive,
    BookOpen,
    ChartNoAxesColumn,
    ChartNoAxesGantt,
    Paperclip,
    FileText,
    FolderGit2,
    GitFork,
    GitPullRequest,
    Rewind,
    ShipWheel,
    PenLine,
    RotateCcwClock,
    CalendarDays,
    LayoutDashboard,
    ListTree,
    AlarmClock,
    Pin,
    MessageSquare,
    Zap,
    Workflow,
    Target,
    History as HistoryIcon,
    CornerDownRight,
    SearchX,
    Flag,
    Columns3,
    TimerReset,
    Play,
    Mail,
    Moon,
    Infinity as InfinityMark,
  } from '@lucide/svelte';
  import Spinner from '$lib/components/Spinner.svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import {
    pcActive,
    pcBusy,
    pcHold,
    pcMarks,
    pcName,
    pcJob,
    pcQueueTitle,
    pcReservationTitle,
    pcTaskShown,
    type PcBuilds,
    type PcGrant,
    type PcMessage,
    type PcReservation,
    type PcSlot,
    type PcTask,
    type PcTrain,
    type PcTurn,
    type PcWait,
  } from '$lib/pc-reservations';
  import {
    arrivingMail,
    compactingNow,
    mailRead,
    unreadByChat,
    unreadNote,
  } from '$lib/sidebar-motion';
  import MessageFlights from '$lib/components/MessageFlights.svelte';
  import CompactingMark from '$lib/components/CompactingMark.svelte';
  import LimitMark from '$lib/components/LimitMark.svelte';
  import GaugeMark from '$lib/components/GaugeMark.svelte';
  import HourglassMark from '$lib/components/HourglassMark.svelte';
  import WorkMark from '$lib/components/WorkMark.svelte';
  import MonitorMark from '$lib/components/MonitorMark.svelte';
  import {
    abandonedReplyError,
    initialWorkspace,
    providerIds,
    providers,
    historyFor,
    lastReplyOf,
    messageSchema,
    messageText,
    settingsFor,
    rememberModel,
    rememberReasoning,
    rememberAgent,
    type ChatSettings,
    type Reasoning,
    type Conversation,
    type Message,
    type ProviderId,
    type ProviderStatus,
    type RunEvent,
    type RunRequest,
    type Workspace,
    type ChatLocation,
  } from '$lib/domain';
  import {
    desktop,
    loadWorkspace,
    loadDrafts,
    saveDrafts,
    keepDraftImages,
    imagesLacking,
    shareDraftImage,
    readRelayDrafts,
    relayDrafts,
    watchRelayDrafts,
    writeRelayDrafts,
    loadModels,
    readUsage,
    watchAccountUpdates,
    watchBackgroundWork,
    watchPeerReplies,
    watchPcReservations,
    watchUsageRefresh,
    accountUsageRevision,
    generateTitle,
    cancelTitle,
    generateFolderIcon,
    steerRun,
    goOnAfterStop,
    type Stayed,
    saveWorkspace,
    detectProviders,
    runAgent,
    followRun,
    liveRuns,
    resumeJobs,
    unresumedJobs,
    type LiveRun,
    cancelRun,
    abandonedReplies,
    releaseConversation,
    closeConversation,
    releaseChatProcess,
    pruneLeases,
    pruneWorktrees,
    signIn,
    runInConsole,
    openLink,
    claudePagesInApp,
    closeClaudePages,
    windowFocused,
    backFromClaudePage,
    getInstallation,
    appSession,
    discoverWsl,
    inspectEnvironmentClis,
    configureRuntime,
    detectConnection,
    detectEnvironmentLogin,
    connectRelay,
    disconnectRelay,
    pollRelay,
    pollRelayNow,
    publishQueuedImages,
    relaySyncLeft,
    relaySyncNotice,
    resolveRelaySettings,
    listFolders,
    resumeRelay,
    watchBrowserSession,
    workspaceStorageScope,
    BrowserWorkspaceStorageError,
    LostRequestError,
    OfflineHostError,
    browserExport,
    exportSaved,
    holdsLightChats,
    holdsLightPages,
    readWholeChats,
    relayHolds,
    storeKeepsWork,
    forgetChatCopies,
    keepChatCopies,
    appRecordsReplies,
    askRecordsReplies,
    recordingIn,
    recordingReply,
    appSendsMessages,
    askSendsMessages,
    appAnswersDevices,
    askAnswersDevices,
    appRunsWorkflows,
    askRunsWorkflows,
    watchDeviceWork,
    holdQueuedHere,
    sendMessage,
    tellWorkflowChats,
    watchBegunReplies,
    withholdMessages,
    readAdopted,
    noteAdopted,
    noteAdoptedMeta,
    watchAppSync,
    readChatImage,
    storeChatImages,
    listScreens,
    regroupScreens,
  } from '$lib/transport';
  import {
    isLightMessage,
    messageIds,
    messagesById,
    restoreChat,
    sameMarkdown,
    workSignature,
  } from '$lib/light-chats';
  import { MissingPiece } from '$lib/pieces';
  import { createKeptWork, withSavedWork } from '$lib/kept-work';
  import ScreenView from '$lib/components/ScreenView.svelte';
  import DriverPicker from '$lib/components/DriverPicker.svelte';
  import { WorkflowClient } from '$lib/workflow-client.svelte';
  import type { ChatSpec, Readiness, WorkflowHost } from '$lib/workflow-engine';
  import type { WorkflowPickers } from '$lib/workflow-view';
  import {
    WORKFLOW_ACCOUNT,
    newDefinition,
    ownedChats,
    runActive,
    type RunDriverChoice,
    type WorkflowSummary,
  } from '$lib/workflow-model';
  import { noSubchats, placeSubchats, type PlacedRun, type Subchat } from '$lib/subchats';
  import {
    ranAgents,
    relatedDetail,
    relatedGoesOn,
    relatedTo,
    type Related,
  } from '$lib/related';
  import {
    atWork,
    runForStarter,
    startedFrom,
    startedRows,
    starters,
    standing,
    waitsAfterStop,
    withStarted,
    answeredNext,
    answersAgent,
    goesOnFor,
    toldReply,
    worksForStarter,
    type Sender,
  } from '$lib/started-chats';
  import { ChatCalls, endedSenders, type ChatCallsState } from '$lib/chat-calls';
  import { reportsOf, type ChatHost, type StartSpec } from '$lib/chat-tools';
  import type { StartedCard } from '$lib/components/StartedChats.svelte';
  import {
    DYNAMIC_FROM_CHAT,
    ORCHESTRATOR_INSTRUCTIONS,
    STATIC_FROM_CHAT,
    assistantInstructions,
  } from '$lib/workflow-prompts';
  import { presetDefinition, presets, type PresetId } from '$lib/workflow-presets';
  import {
    highestReasoning,
    rememberWorkflowAgent,
    rememberWorkflowMode,
    workflowAgent,
    workflowMode,
  } from '$lib/workflow-preferences';
  import {
    loadScreenData,
    notifyWorkflow,
    runScreenAction,
    saveScreenData,
    answerWorkflowCall,
    startWorkflowCommand,
    stopScreenJob,
    workflowCommandOutcome,
    noteMonitoredChats,
    setMonitoredChats,
    setQuietChats,
    setShownTogether,
    setUnlistedChats,
    showPendingCount,
    createComparisonWorktrees,
    removeComparisonWorktrees,
    createWorktree,
    inspectWorktree,
    readRepository,
    removeWorktree,
    switchBranch,
    workflowHookUrl as webhookUrl,
    readInstructionFiles,
  } from '$lib/transport';
  import { contextKey, type ContextSnapshot } from '$lib/context';
  import { instructionBadge, instructionPlace, instructionWarnings } from '$lib/instruction-size';
  import { undismissed } from '$lib/instruction-dismissals.svelte';
  import { notificationWorkflow } from '$lib/notifications';
  import { type ScreenDetail, type ScreenGroup, type ScreenSummary } from '$lib/screens';
  import ScreenTree from '$lib/components/ScreenTree.svelte';
  import {
    keptGroups,
    regrouped,
    regroupLocally,
    screenTree,
    type RegroupRequest,
    type ScreenTreeSection,
  } from '$lib/screen-groups';
  import type { PublishedArtifact } from '$lib/published-artifacts';
  import ChatInstructions from '$lib/components/ChatInstructions.svelte';
  import InputTemplates from '$lib/components/InputTemplates.svelte';
  import {
    appendTemplateInput,
    inputTemplatesSchema,
    type InputTemplate,
  } from '$lib/input-templates';
  import { claudeInstructions } from '$lib/claude-instructions';
  import { codexInstructions } from '$lib/codex-instructions';
  import { implementablePlan, implementPlanText } from '$lib/plan-implementation';
  import {
    chatGoal,
    goalCommand,
    reviewCommand,
    type GoalAction,
    type ReviewRequest,
  } from '$lib/codex-goals';
  import GoalBar from '$lib/components/GoalBar.svelte';
  import {
    withAutoCompactDefault,
    withStartingSize,
    type AutoCompactAgent,
  } from '$lib/auto-compact-defaults';
  import ConversationContextMenu from '$lib/components/ConversationContextMenu.svelte';
  import { forkConversation, forkPoint } from '$lib/forks';
  import ModelContext from '$lib/components/ModelContext.svelte';
  import TimeReportDialog from '$lib/components/TimeReportDialog.svelte';
  import CostReport from '$lib/components/CostReport.svelte';
  import { costChoices, type CostSource } from '$lib/cost-report';
  import ReservationsDialog from '$lib/components/ReservationsDialog.svelte';
  import ResourceTracker from '$lib/components/ResourceTracker.svelte';
  import ResourcesDialog from '$lib/components/ResourcesDialog.svelte';
  import { ResourceWatch } from '$lib/resource-watch.svelte';
  import ModelMark from '$lib/components/ModelMark.svelte';
  import ReasoningLevel from '$lib/components/ReasoningLevel.svelte';
  import { applyRunEvent, savesAtOnce, toolElapsed } from '$lib/activity';
  import { planCountText, runningPlanProgress } from '$lib/plans';
  import { clock } from '$lib/clock';
  import { awaitingAnswer, type QuestionAnswer } from '$lib/questions';
  import { persistentName, persists, restingLabel, restsNow } from '$lib/persistent-mode';
  import { applyQuestionDraft, type QuestionDraft } from '$lib/question-drafts';
  import {
    heardBackgroundWork,
    heardOwnTurns,
    latestReply,
    messageBackgroundWork,
    type BackgroundWorkEvent,
    type HostBackgroundWork,
    type OwnTurns,
  } from '$lib/background-work';
  import { MonitorWatch } from '$lib/monitor-watch.svelte';
  import WindowTitlebar from '$lib/components/WindowTitlebar.svelte';
  import BrowserStatus from '$lib/components/BrowserStatus.svelte';
  import WorkspaceLogin from '$lib/components/WorkspaceLogin.svelte';
  import ToolbarActions from '$lib/components/ToolbarActions.svelte';
  import PanelResize from '$lib/components/PanelResize.svelte';
  import SidebarResize from '$lib/components/SidebarResize.svelte';
  import FleetManager from '$lib/components/FleetManager.svelte';
  import FolderBrowser from '$lib/components/FolderBrowser.svelte';
  import {
    locationKey,
    locationExecutionId,
    locationExecutionEnvironment,
    computerFolderEnvironments,
    insideDistribution,
    folderName,
    ensureLocationConnections,
    ensureEnvironmentConnections,
    environmentOffers,
    addHostAccounts,
    loginIdentity,
    type LoginIdentities,
    locationConnections,
    rememberLocation,
    knownLocations,
    projectLocation,
    conversationLocation,
    byProject,
    firstUses,
    groupConversations,
    historySectionId,
    nextActiveConversation,
    scratchLocation,
    type PinnedChat,
  } from '$lib/locations';
  import {
    appSessionSchema,
    recordAppSession,
    sessionTimeline,
    startOfDay,
  } from '$lib/app-sessions';
  import { chatDays } from '$lib/chat-days';
  import {
    folderIconIndex,
    folderIconKey,
    folderIconOf,
    folderIconSchema,
    withFolderIcon,
  } from '$lib/folder-icons';
  import FolderIcon from '$lib/components/FolderIcon.svelte';
  import {
    dueSnoozes,
    latestStart,
    snoozeIndex,
    snoozeState,
    withSnooze,
    withoutSnooze,
  } from '$lib/snoozes';
  import { pinIndex, withPin, withoutPin } from '$lib/pins';
  import {
    changedComparison,
    comparisonIndex,
    comparisonRunning,
    laterRuns,
    leadChat,
    listedChats,
    listedPendingCount,
    monitoredRows,
    quietRun,
    waitingRuns,
    withComparison,
    withoutComparison,
    type Comparison,
  } from '$lib/comparisons';
  import ComparisonView, { type ComparedRun } from '$lib/components/ComparisonView.svelte';
  import CompareRuns from '$lib/components/CompareRuns.svelte';
  import ComparisonDialog from '$lib/components/ComparisonDialog.svelte';
  import {
    asLastBranch,
    askedBranch,
    lostWork,
    sameWork,
    movedMentions,
    startingBranch,
    worktreeAt,
    worktreeName,
    type ChatWorktree,
    type HeldWork,
    type LastBranch,
    type Repository,
    type Switched,
  } from '$lib/chat-worktrees';
  import { Repositories } from '$lib/repositories.svelte';
  import ChatStart from '$lib/components/ChatStart.svelte';
  import SwitchBranchDialog from '$lib/components/SwitchBranchDialog.svelte';
  import WorktreeDialog from '$lib/components/WorktreeDialog.svelte';
  import { orderIndex, withMove, withoutRanks } from '$lib/sidebar-order';
  import {
    focusItem,
    keyToReorder,
    orderList,
    pressToReorder,
    type MoveOptions,
    type OrderList,
  } from '$lib/reorder';
  import {
    continueStep,
    continueText,
    goesOnByItself,
    heldPlan,
    heldUntil,
    limitNotes,
    startedPlan,
    waitingPlan,
  } from '$lib/auto-continue';
  import { atLimit, limitedReply, limitedUntil, limitWait } from '$lib/limit-resets';
  import { rowIcon } from '$lib/row-icon';
  import {
    rowClass,
    rowMarked,
    rowStands,
    standsSince,
    type RowStand,
  } from '$lib/row-stand';
  import RowEnd from '$lib/components/RowEnd.svelte';
  import RowLights from '$lib/components/RowLights.svelte';
  import RowMark from '$lib/components/RowMark.svelte';
  import RowTitle from '$lib/components/RowTitle.svelte';
  import { cutOffShown } from '$lib/after-stop';
  import { cutOffReply, stillAsks } from '$lib/cut-off';
  import { idleCompactDue, idleCompactPlan } from '$lib/idle-compact';
  import { exhaustedUntil } from '$lib/workflow-usage';
  import { accountColorIndex, accountColorValue, assignAccountColors } from '$lib/account-colors';
  import {
    accountActivity,
    balanceGroups,
    balancedAccount,
    excludedConnections,
    workflowCandidates,
    type PoolReading,
  } from '$lib/account-balance';
  import { expectedLimits, rememberShownLimits } from '$lib/shown-limits';
  import { loadUsageReadings, saveUsageReadings } from '$lib/usage-cache';
  import {
    accountKeys,
    noLimitUse,
    type LimitAccounts,
    type LimitUseEstimate,
  } from '$lib/limit-use';
  import { createReplyReader, inSlices } from '$lib/limit-replies';
  import { createLimitThread } from '$lib/limit-thread';
  import AccountMark from '$lib/components/AccountMark.svelte';
  import ChatUses from '$lib/components/ChatUses.svelte';
  import { chatUses } from '$lib/chat-uses';
  import {
    registerInstallation,
    registerWslEnvironments,
    accountName,
    connectionLabel,
    executionHost,
    computerViewId,
    computerViews,
    type CliInventory,
    type Connection,
    type Installation,
    type WslDiscovery,
  } from '$lib/fleet';
  import { applySharedMeta, replaceFields, sharedMeta, sharedOf, type Presence } from '$lib/sync';
  import {
    fallbackModels,
    fastModeBlock,
    fastModeTitle,
    modelChoices,
    reasoningName,
    reasoningScale,
    unlistedModel,
    type ModelCatalog,
  } from '$lib/models';
  import ChoicePicker from '$lib/components/ChoicePicker.svelte';
  import PlanModePicker from '$lib/components/PlanModePicker.svelte';
  import ComposerCommands from '$lib/components/ComposerCommands.svelte';
  let composerCommands = $state<ComposerCommands>();
  let draftMentions = $state<import('$lib/mentions').Mention[]>([]);
  let staleMentionTokens = $state<string[]>([]);
  let mentionSelection = $state('');
  const hasComposerMentions = $derived(!!draftMentions.length || !!staleMentionTokens.length);
  let modelPicker = $state<ChoicePicker>();
  let reasoningPicker = $state<ChoicePicker>();
  let agentPicker = $state<ChoicePicker>();
  let usageExpanded = $state(false);
  let preparingCommand = false;
  import { separateMemory, summarizeFileChanges } from '$lib/file-changes';
  import { allUndone, keptEdits, markUndone, type UndoneMark } from '$lib/undone-edits';
  import MessageView from '$lib/components/MessageView.svelte';
  import ArtifactViewer from '$lib/components/ArtifactViewer.svelte';
  import SubagentPanel from '$lib/components/SubagentPanel.svelte';
  import FileViewer from '$lib/components/FileViewer.svelte';
  import { provideFileViewer } from '$lib/file-viewer.svelte';
  import { releaseHiddenDialogs } from '$lib/dialog-backdrop';
  import {
    carriedSubagents,
    findSubagent,
    replyTools,
    toldSubagents,
    workingSubagents,
    type WorkingSubagent,
  } from '$lib/subagents';
  import ClaudePageViewer from '$lib/components/ClaudePageViewer.svelte';
  import {
    closeShown,
    createReplyOpens,
    docks,
    followPage,
    leaveChats,
    newestPage,
    renewElsewhere,
    panelRoom,
    shownId,
    showOpened,
    type Reported,
    type ShownArtifact,
    type SubagentView,
  } from '$lib/side-panels';
  import { provideRecall, recalled, type ChatRecall } from '$lib/chat-recall';
  import { findPlace, holdAnchor, readPlace, type Anchor, type ChatPlace } from '$lib/chat-places';
  import { codeBlockAction, consoleShells, performCodeBlockAction } from '$lib/code-blocks';
  import { artifactCardAction, deliveredPage, recordArtifact, type Artifact } from '$lib/artifacts';
  import ImageAttachments from '$lib/components/ImageAttachments.svelte';
  import {
    readImage,
    imageTypes,
    supportsImages,
    storedImage,
    type DraftImage,
    type StoredImage,
  } from '$lib/images';
  import {
    choiceTime,
    composerMessage,
    enqueueMessage,
    holdQueued,
    mentionsFit,
    queuedPreview,
    queueStep,
    queuesByChat,
    takeOverTarget,
    withoutChat,
    withoutQueued,
    type QueuedMessage,
  } from '$lib/queue';
  import { createDraftExchange, type TakenDraft } from '$lib/draft-exchange';
  import {
    draftKey,
    hasDraft,
    knownAt,
    mergeSavedDrafts,
    nextStamp,
    readClearedDrafts,
    readSavedDrafts,
    restoredDraft,
    sameDraft,
    savedDraft,
    savedScratch,
    scratchIdOf,
    scratchTitle,
    sharedDraft,
    type ClearedDraft,
    type Draft,
    type DraftChange,
    type DraftContent,
    type DraftEntry,
    type SavedDraft,
    type SavedScratch,
    type ScratchChat,
    type ScratchWorkflow,
  } from '$lib/drafts';
  import {
    fastModeName,
    effortName,
    replyAccountSwitches,
    replyModelName,
    replySettingsChanged,
    replySwitches,
    selectedModelName,
    replyTimeTotals,
  } from '$lib/replies';
  import { earlierUsage } from '$lib/spend';
  import { claudeCosts } from '$lib/claude-costs';
  import UsagePanel from '$lib/components/UsagePanel.svelte';
  import QuotaBars, { quotaBarsWidth } from '$lib/components/QuotaBars.svelte';
  import type { BalanceAgent } from '$lib/components/NewChatSettings.svelte';
  import SettingsPage from '$lib/components/SettingsPage.svelte';
  import BrandMark from '$lib/components/BrandMark.svelte';
  import SidebarEmpty from '$lib/components/SidebarEmpty.svelte';
  import {
    estimatePromptTokens,
    limitSlot,
    limitSlots,
    usageKey,
    snapshotFor,
    visibleLimits,
    type LimitSlot,
    type UsageSnapshot,
  } from '$lib/usage';
  import { mergeLiveUsage, type AccountUpdate } from '$lib/live-usage';
  import { createVirtualSpace, type VirtualSpace } from '$lib/virtual-space';
  import { atEnd, createSeenEnd, scrollsBy, watchReader } from '$lib/seen-end';
  import {
    answerPlace,
    endedSince,
    lastSeen,
    readWords,
    sameWords,
    showsAnswer,
    type LastSeen,
    type ReadWords,
  } from '$lib/answer-top';
  import '$lib/styles.css';
  import { appearance, initAppearance } from '$lib/appearance.svelte';

  initAppearance();

  type View = 'chat' | 'connections' | 'settings' | 'costs' | 'screen' | 'workflow';
  let installation = $state<Installation>();
  let wslDiscovery = $state<WslDiscovery>();
  let wslError = $state('');
  let wslRefreshing = false;
  let connectionStatuses = $state<Record<string, ProviderStatus>>({});
  // Existing CLI login reports per locally managed environment, kept only for this session.
  let environmentLogins = $state<Record<string, Partial<Record<ProviderId, ProviderStatus>>>>({});
  let cliInventories = $state<Record<string, CliInventory>>({});
  const connectionChecks = new Map<string, Promise<void>>();
  // When each connection's sign-in was last checked, so opening the Agent picker often stays cheap.
  const connectionCheckedAt = new Map<string, number>();
  let presence = $state<Presence[]>([]);
  // Whether the relay reported the computers since this window loaded or paired: until then, an
  // account of another computer may still turn out readable, so its last reading stands.
  let presenceHeard = $state(false);
  let paired = $state(false);
  let workspaceSession = $state(0);
  let syncStatus = $state('');
  let syncError = $state('');
  // Conversations a working sync leaves on this device, named apart from errors: a notice never
  // makes another computer read as offline or keeps a chat from running there.
  let syncNotice = $state('');
  let view = $state<View>('chat');
  // The account Connections was opened for, shown there with its sign-in on that visit.
  let connectionsHighlight = $state('');
  let sidebarWidth = $state<number>();
  let viewportWidth = $state(1024);
  let sidebarOpen = $state(false);
  let online = $state(true);
  const mobile = $derived(viewportWidth <= 650);
  let sidebarElement = $state<HTMLElement>();
  // A finger dragging the drawer keeps it between closed and open until it lifts,
  // and the drawer then carries itself the rest of the way.
  let drawerDrag = $state<number>();
  let drawerSettling = $state(false);
  let drawerSettleTimer: ReturnType<typeof setTimeout>;
  async function toggleSidebar(open: boolean) {
    sidebarOpen = open;
    await tick();
    if (open) sidebarElement?.querySelector<HTMLButtonElement>('.mobile-close')?.focus();
    else document.querySelector<HTMLButtonElement>('.mobile-menu')?.focus();
  }
  let workspace = $state<Workspace>(initialWorkspace());
  let loaded = $state(false);
  let storageError = $state('');
  // The desktop app stopped answering this window's calls (src/lib/window-answers.ts).
  let appNotAnswering = $state(false);
  let notice = $state('');
  let appUpdate = $state<AppUpdateStatus>();
  let cliUpdates = $state<CliUpdates>();
  let restartingForUpdate = $state(false);
  let statuses = $state<ProviderStatus[]>([]);
  let refreshing = $state(false);
  // Accounts followed until they report ready, by connection or by provider for its own login:
  // for ten minutes after Antigravity's terminal opens, and for a minute after a CLI reports
  // that its sign-in finished. Several may be followed at once.
  const pendingSignIns = new Map<
    string,
    { provider: ProviderId; connectionId?: string; until: number }
  >();
  // Sign-ins this computer runs without a terminal, by the connection (or provider login) they
  // sign in to: waiting for the browser, or ended with a reason to show.
  let signIns = $state<Record<string, SignInView>>({});
  // The notice that asked to finish the latest sign-in opened here, by the key it is followed
  // under. It leaves once that sign-in no longer waits; one that connects adds no notice, since
  // its account reads connected.
  let signInPrompt: { key: string; text: string } | undefined;
  let activeId = $state<string | null>(null);
  let historyAction = $state<{
    kind: 'rewind' | 'files';
    conversationId: string;
    session: number;
    runId?: string;
  }>();
  let historyBusy = $state(false);
  let historyError = $state('');
  $effect(() => {
    if (
      historyAction &&
      (historyAction.session !== workspaceSession ||
        activeId !== historyAction.conversationId ||
        view !== 'chat' ||
        activeRunning)
    )
      historyAction = undefined;
  });
  // A rewind or Undo error belongs to the conversation it was raised in.
  $effect(() => {
    void activeId;
    untrack(() => (historyError = ''));
  });
  let draftSettings = $state<ChatSettings>(untrack(() => settingsFor(workspace.preferences)));
  // Whether the open new chat starts on the least used account of its agent (Settings → New
  // chats), which it does until an account is chosen for it.
  let draftBalanced = $state(false);
  let draftLocation = $state<ChatLocation>();
  // Where a new chat in a git repository starts: the branch chosen for it, or
  // the one last chosen in its folder when it began there, or the one the folder is on, and whether
  // it gets a worktree of its own, or as the last new chat in that folder did.
  let draftBranch = $state<string>();
  let draftLastBranch = $state.raw<LastBranch>();
  let draftWorktree = $state<boolean>();
  let draftComputerId = $state('');
  let folderBrowserOpen = $state(false);
  let selectingLocation = $state(false);
  let locationPending = $state(false);
  let locationGeneration = 0;
  let settingsRevision = 0;
  let collapsedGroups = $state<Record<string, boolean>>({});
  // Rows whose sub-chats the reader folded away or unfolded (requested 2026-12-20), by `chat:`,
  // `run:` or `workflow:` and the row's id, kept in this window like folded folders.
  let foldedSubchats = $state<Record<string, boolean>>({});
  function foldSubchats(key: string, folded: boolean) {
    foldedSubchats[key] = folded;
  }
  let conversationScope = $state<'active' | 'history' | 'screens'>('active');
  // Screens (docs/promises/screens.md): each computer keeps its own and lists them when asked. This
  // window keeps the lists it read for the session, by the host that answered, with the groups it
  // files them in (none from a computer of a release before groups).
  type ScreenShelf = {
    screens: ScreenSummary[];
    groups?: ScreenGroup[];
    loading: boolean;
    error?: string;
    checkedAt?: number;
  };
  let screenShelves = $state<Record<string, ScreenShelf>>({});
  let openedScreen = $state<{ environmentId: string; id: string }>();
  // Every screen this window opened stays open, shown or not, so its page keeps what it showed
  // while another chat, screen or page is on screen (requested 2026-10-30); its key names the
  // workspace session it belongs to. Reload, deletion and a workspace change end one.
  let keptScreens = $state<{ key: string; environmentId: string; id: string }[]>([]);
  // The workflow or run the main area shows as a page.
  let openedWorkflow = $state<string>();
  // The run of it the page shows in its place, and the run each workflow shows beside its chat,
  // by workflow.
  let openedWorkflowRun = $state<string>();
  let panelRuns = $state<Record<string, string | undefined>>({});
  // Whether a workflow shows its chat beside its graph, by workflow; window memory only. It opens
  // while the workflow is made and when you open a chat of it, and opening the workflow again
  // leaves it to the workflow's kind (`chatCardOpen`; requested 2026-10-19 and 2026-10-20).
  let workflowChatOpen = $state<Record<string, boolean>>({});
  // The chat card's width beside a workflow's graph, which its right edge resizes, and the space
  // it shares.
  let chatCardWidth = $state<number>();
  let chatWorkspaceWidth = $state(0);
  // Where a mission a new mission chat starts runs, chosen beside its composer.
  let missionDriver = $state<RunDriverChoice>();
  // The graph library loads with the first workflow opened, not with every start of the page.
  let workflowViewModule: Promise<typeof import('$lib/components/WorkflowView.svelte')> | undefined;
  const workflowView = () =>
    (workflowViewModule ??= import('$lib/components/WorkflowView.svelte'));
  let workflowDraftModule: Promise<typeof import('$lib/components/WorkflowDraft.svelte')> | undefined;
  const workflowDraftView = () =>
    (workflowDraftModule ??= import('$lib/components/WorkflowDraft.svelte'));
  // The chats a workflow started, known by their first message, which it sent: the workflows'
  // until their store has listed its runs (`WorkflowClient.settled`), read only until then.
  const workflowStartedChats = $derived(
    new Set(
      workspace.conversations.flatMap((c) => (c.messages[0]?.sentBy === 'workflow' ? [c.id] : [])),
    ),
  );
  // Definitions and runs, and the runs this desktop drives.
  const workflows = new WorkflowClient({
    host: () => (loaded && installation ? workflowHost : undefined),
    drives: desktop(),
    alert: (summary, alert) => {
      // A run on screen needs no alert of its own.
      if (runShown(summary.id) && windowFocused()) return;
      void notifyWorkflow(summary.id, alert);
    },
    chatCall: (call) => chatCalls.answer(call),
    // Where the app follows the chats agents start, what their starters have yet to hear.
    unheard: (chats, asked) => {
      chatCallsState.unheard = chats;
      askedChats = asked;
    },
    workflowStarted: () => workflowStartedChats,
    relayPending: () => relayRestorePending,
  });
  // The chats agents start with chat_start, as this computer follows them for the chats that
  // started them (src/lib/chat-calls.ts, docs/promises/agents-and-chats.md).
  const chatCallsState = $state<ChatCallsState>({ waits: [], unheard: {} });
  // The chats whose agents need an answer of others, which they did not start, each with those.
  let askedChats = $state.raw<Record<string, string[]>>({});
  const chatCalls = new ChatCalls({
    state: chatCallsState,
    host: () => (loaded && installation ? startHost : undefined),
    answer: answerWorkflowCall,
  });
  // A workflow's chats, with those their agents started, stay with their workflow, and a
  // comparison's later runs with its first.
  const workflowChats = $derived(withStarted(workflows.chats, workspace.conversations));
  const hiddenChats = $derived(
    workspace.comparisons?.length
      ? new Set([...workflowChats, ...laterRuns(workspace.comparisons)])
      : workflowChats,
  );
  // Comparisons by the chats of their runs (src/lib/comparisons.ts).
  const comparisonsByChat = $derived(comparisonIndex(workspace.comparisons));
  let modelGeneration = 0;
  let models = $state<ModelCatalog>(structuredClone(fallbackModels));
  let modelsLoading = $state(false);
  const modelCache = new Map<string, { catalog: ModelCatalog; checkedAt: number }>();
  const modelRequests = new Map<string, Promise<ModelCatalog>>();
  let usageSnapshots = $state<Record<string, UsageSnapshot>>({});
  let usageLoading = $state<Record<string, boolean>>({});
  let usageErrors = $state<Record<string, string>>({});
  // The accounts' readings are kept on this device a moment after they change, so the next start
  // shows them while it reads the accounts again (src/lib/usage-cache.ts).
  let usageSaveTimer: ReturnType<typeof setTimeout> | undefined;
  const knownConnections = () => new Set(workspace.fleet.connections.map((c) => c.id));
  function keepUsageSoon() {
    estimateLimitUseSoon();
    if (usageSaveTimer) return;
    const scope = workspaceStorageScope();
    usageSaveTimer = setTimeout(() => {
      usageSaveTimer = undefined;
      if (scope === workspaceStorageScope())
        saveUsageReadings(scope, $state.snapshot(usageSnapshots), knownConnections());
    }, 1000);
  }
  let prompt = $state('');
  let templatesOpen = $state(false);
  $effect(() => {
    if (view !== 'chat') templatesOpen = false;
  });
  let attachedImages = $state<DraftImage[]>([]);
  // Unsent composer content per chat and per scratch chat, saved on this device and shown by the
  // workspace's others too.
  const drafts = new Map<string, Draft>();
  const changedDrafts = new Map<string, number>();
  // When the drafts cleared within the last month, here or on another device, were cleared.
  const clearedDrafts = new Map<string, number>();
  // Drafts between this device and the workspace's others, through the relay.
  const draftExchange = createDraftExchange({
    store: () => (draftsReady ? relayDrafts() : undefined),
    read: readRelayDrafts,
    write: writeRelayDrafts,
    keys: () => [...drafts.keys(), ...clearedDrafts.keys()],
    entry: draftEntry,
    take: takeDraft,
    agreed: (key) => saveDraftSoon(key, knownAt(drafts.get(key), clearedDrafts.get(key))),
    pictured: () => [...drafts].flatMap(([key, draft]) => (draft.images.length ? [key] : [])),
    restamp: (key, updatedAt) => {
      const draft = drafts.get(key);
      if (!draft) return;
      drafts.set(key, { ...draft, updatedAt });
      saveDraftSoon(key, updatedAt);
    },
    lacking: imagesLacking,
    upload: (image) =>
      shareDraftImage(
        [...drafts.values()].flatMap((d) => d.images).find((i) => i.id === image.id) ?? image,
      ),
  });
  let composerDraftKey = '';
  let draftsReady = false;
  let draftTimer: ReturnType<typeof setTimeout> | undefined;
  let draftSaves = Promise.resolve();
  // Settles once all that was to be saved is, the images attached to the drafts included.
  let draftsKept: Promise<unknown> = draftSaves;
  let draftSaveFailed = false;
  // New conversations not sent yet. Every new chat opens its own scratch chat, and those with
  // unsent content stay in the sidebar until they are sent or discarded. `balanced` lasts for
  // the session: a saved scratch chat keeps the account it had.
  type Scratch = ScratchChat & { title: string; filled: boolean; balanced?: boolean };
  let scratches = $state<Scratch[]>([]);
  let scratchId = $state('');
  $effect(() => {
    const content = {
      text: prompt,
      images: $state.snapshot(attachedImages),
      mentions: $state.snapshot(draftMentions),
      staleMentions: $state.snapshot(staleMentionTokens),
      mentionScope: mentionSelection,
    };
    untrack(() => {
      if (!loaded) return;
      composerDraftKey ||= currentDraftKey();
      keepDraft(content);
    });
  });
  // A light Viewer shows the open chat's recorded work, read whole from the relay, whenever another
  // chat opens, and lets the one left go back to light. The desktop window does the same with
  // this computer's files, for the chats on screen.
  $effect(() => {
    void activeId;
    void comparisonGrid;
    void activeComparison?.id;
    if (loaded) untrack(() => void showWork());
  });
  // The open scratch chat keeps the computer, folder, start and settings chosen for it.
  $effect(() => {
    const id = scratchId,
      open = loaded && !activeId;
    const place = {
      computerId: draftComputerId,
      location: locationPending ? undefined : $state.snapshot(draftLocation),
      settings: $state.snapshot(draftSettings),
      branch: draftBranch,
      lastBranch: draftLastBranch,
      worktree: draftWorktree,
    };
    untrack(() => {
      if (open && id) placeScratch(id, place);
    });
  });
  let forking = $state(false);
  let attachmentError = $state('');
  let imagesLoading = $state(false);
  // A message's images are being kept in the image store before it is sent.
  let imagesSending = $state(false);
  let imageDragDepth = $state(0);
  let attachmentGeneration = 0;
  let imageInput = $state<HTMLInputElement>();
  let query = $state('');
  // A light Viewer holds every chat without the work its replies recorded (src/lib/light-chats.ts),
  // which the relay keeps, and shows the open chat's from the relay's whole copy. The chats that
  // may hold work here, those showing the relay's, and the work each message shows, so an
  // unchanged copy is not shown again.
  const chatsWithWork = new Set<string>();
  const workShown = new Set<string>();
  const shownWork = new Map<string, string>();
  let workReading = 0;
  // The open chat whose reader was told that the relay lost a part of it.
  let lossTold: string | undefined;
  // The chat that shows the relay's work since it was opened, which the page reads.
  let workHere = $state.raw<string>();
  // The desktop window holds its chats light too, the work of their replies kept in this
  // computer's files (src/lib/kept-work.ts): whole only the chats on screen and those at work.
  // `chatsWithWork` then names the chats that may hold work here.
  const keptWork = createKeptWork();
  // Saves queued or under way, whose conversations their files do not hold yet.
  let savesUnderWay = 0;
  // Chats whose work is being read back from their files.
  const workReads = new Map<string, Promise<void>>();
  // When each chat last changed or arrived here. One keeps its work a while longer: what a reply
  // just did is still read, by the alert about its end and by the poll that follows a reply
  // another computer runs.
  const workTouched = new Map<string, number>();
  const workGrace = 30_000;
  let settleLater: ReturnType<typeof setTimeout> | undefined;
  /**
   * A conversation that comes whole, as a sync merged it, a fork copied it or an import read it,
   * as the window's state takes it: light (`keptWork.arriving`). `holding` then gives its work to
   * a chat that shows it or is at work, which lets it go again once it is saved.
   */
  const entering = (incoming: Conversation) =>
    storeKeepsWork() ? keptWork.arriving(incoming) : incoming;
  function holding(live: Conversation, incoming: Conversation) {
    if (!storeKeepsWork()) return;
    chatsWithWork.add(live.id);
    if (untrack(() => keptWork.attach(live, incoming))) snapshots.touch(live.id);
  }
  // The chats opened last, the open one first, which keep their work here too, so that going
  // back and forth between a few chats shows each at once.
  let recentChats: string[] = [];
  /**
   * The chats that hold their work here for the reader: the open one, a comparison's runs, and
   * the few opened before it.
   */
  function shownChats(): Set<string> {
    if (activeId && recentChats[0] !== activeId)
      recentChats = [activeId, ...recentChats.filter((id) => id !== activeId)].slice(0, 5);
    const shown = new Set<string>(recentChats);
    if (activeId) shown.add(activeId);
    if (comparisonGrid && activeComparison)
      for (const run of activeComparison.runs) shown.add(run.conversationId);
    return shown;
  }
  /** Gives a chat back the work of its replies that the window left to its file. */
  function wholeChat(id: string): Promise<void> {
    if (!storeKeepsWork()) return Promise.resolve();
    const conversation = workspace.conversations.find((c) => c.id === id);
    if (!conversation || !untrack(() => keptWork.keeps(conversation))) return Promise.resolve();
    let reading = workReads.get(id);
    if (!reading) {
      const session = workspaceSession;
      reading = (async () => {
        try {
          const [saved] = await readWholeChats([id]);
          const live = workspace.conversations.find((c) => c.id === id);
          if (!saved || !live || session !== workspaceSession) return;
          chatsWithWork.add(id);
          if (untrack(() => keptWork.attach(live, saved))) snapshots.touch(id);
        } catch {
          // The chat shows without that work until it is read again.
        } finally {
          workReads.delete(id);
        }
      })();
      workReads.set(id, reading);
    }
    return reading;
  }
  /** Whether a chat is at work, or waits to go on, and so keeps its replies' work here. */
  const workBusy = (conversation: Conversation) =>
    !!runs[conversation.id] ||
    !!hostBackground[conversation.id]?.runs.length ||
    workReads.has(conversation.id) ||
    backgroundReads.has(conversation.id) ||
    !!limitedReply(conversation) ||
    keptWork.running(conversation);
  /**
   * Lets the chats nobody looks at leave their replies' work to their files, once they are at
   * rest and saved as they are here, and reads the work of the chats on screen that lack it.
   */
  function settleWork() {
    if (!loaded || !storeKeepsWork()) return;
    const shown = shownChats();
    for (const id of shown) void wholeChat(id);
    let unsaved = false;
    // How long until the first chat that changed a moment ago may let go.
    let recent = Infinity;
    const now = Date.now();
    const found =
      chatsWithWork.size > 8 ? new Map(workspace.conversations.map((c) => [c.id, c])) : undefined;
    untrack(() => {
      for (const id of [...chatsWithWork]) {
        if (shown.has(id)) continue;
        const conversation = found
          ? found.get(id)
          : workspace.conversations.find((c) => c.id === id);
        if (!conversation) {
          chatsWithWork.delete(id);
          workTouched.delete(id);
        } else if (workBusy(conversation)) continue;
        else if (now - (workTouched.get(id) ?? 0) < workGrace)
          recent = Math.min(recent, workGrace - (now - workTouched.get(id)!));
        else if (savesUnderWay) continue;
        else if (marks.unsavedChat(id)) unsaved = true;
        else {
          if (keptWork.release(conversation)) {
            snapshots.drop(id);
            forgetChatCopies([id]);
          }
          chatsWithWork.delete(id);
          workTouched.delete(id);
        }
      }
    });
    // Saved first, then let go by the pass that follows that save.
    if (unsaved) void flushWorkspace().catch(() => {});
    clearTimeout(settleLater);
    settleLater = undefined;
    if (recent < Infinity)
      settleLater = setTimeout(() => {
        settleLater = undefined;
        settleWork();
      }, recent + 50);
  }
  /**
   * Whether a reply shows before the work it recorded arrived here, as right after its chat opened.
   * Until then nothing tells where what it sent on the way stands (src/lib/shown-places.ts).
   */
  const awaitsWork = (message: Message) =>
    isLightMessage(message) &&
    (storeKeepsWork() ? keptWork.has(message.id) : holdsLightChats() && workHere !== activeId);
  /** Gives the open chat the work its replies recorded, and lets the others go back to light. */
  async function showWork() {
    if (storeKeepsWork()) return settleWork();
    if (!holdsLightChats()) return;
    const id = activeId;
    for (const other of [...chatsWithWork]) if (other !== id) lightenChat(other);
    if (lossTold !== id) lossTold = undefined;
    if (!id || workShown.has(id)) return;
    const reading = ++workReading;
    try {
      const [whole] = await readWholeChats([id]);
      if (reading !== workReading || activeId !== id) return;
      // One the relay lacks yet holds everything here; its work arrives once it moves there.
      if (whole) attachWork(whole);
      else {
        workShown.add(id);
        workHere = id;
      }
    } catch (e) {
      // Tried again after the next sync. Why that may take a while is told once as the chat is opened.
      if (!(e instanceof MissingPiece) || reading !== workReading || lossTold === id) return;
      lossTold = id;
      notice = e.message;
    }
  }
  /** Shows the relay's whole copy of the open chat. */
  function attachWork(whole: Conversation) {
    if (whole.id !== activeId) return;
    const conversation = workspace.conversations.find((c) => c.id === whole.id);
    if (!conversation) return;
    const found = messagesById([whole]);
    const live = runs[conversation.id];
    const pages = holdsLightPages();
    for (const message of [...conversation.messages, ...(conversation.rewind?.removed ?? [])]) {
      const source = found.get(message.id);
      // A message the relay lacks, such as a new fork's, and a reply this window follows as it
      // runs keep their own work; one whose text moved on shows its work after the sync that
      // brings that text.
      if (!source || (live && message.runId === live)) continue;
      if (!sameMarkdown(message, source)) continue;
      const signature = workSignature(source);
      if (shownWork.get(message.id) === signature && !isLightMessage(message, pages)) continue;
      message.blocks = source.blocks;
      if (source.fileChanges) message.fileChanges = source.fileChanges;
      else delete message.fileChanges;
      if (source.memory) message.memory = source.memory;
      else delete message.memory;
      // The source of the pages its reply showed, which a light Viewer holds only for this chat.
      if (pages && source.artifacts) message.artifacts = source.artifacts;
      shownWork.set(message.id, signature);
    }
    chatsWithWork.add(conversation.id);
    workShown.add(conversation.id);
    workHere = conversation.id;
  }
  /** A chat no longer shown lets go of the work the relay keeps for it. */
  function lightenChat(id: string) {
    const conversation = workspace.conversations.find((c) => c.id === id);
    const pages = holdsLightPages();
    let kept = false;
    for (const message of [
      ...(conversation?.messages ?? []),
      ...(conversation?.rewind?.removed ?? []),
    ]) {
      if (isLightMessage(message, pages)) continue;
      // Work only this device holds goes out first, and a reply still running keeps its own.
      if (!relayHolds(message.id) || message.status === 'running') {
        kept = true;
        continue;
      }
      message.blocks = message.blocks.filter((block) => block.type === 'markdown');
      delete message.fileChanges;
      delete message.memory;
      if (pages) delete message.artifacts;
      shownWork.delete(message.id);
    }
    workShown.delete(id);
    if (workHere === id) workHere = undefined;
    if (!kept) chatsWithWork.delete(id);
  }
  /** A chat whose own recorded work arrives here, as a reply this window follows does. */
  const holdWork = (id: string) => {
    if (holdsLightChats()) chatsWithWork.add(id);
  };
  /** A light copy of a chat that arrived, with the work the chat shows here, which a sync keeps. */
  function keepWork(incoming: Conversation, existing: Conversation): Conversation {
    if (!holdsLightChats() || !chatsWithWork.has(existing.id)) return incoming;
    const found = messagesById([existing]);
    return restoreChat(incoming, (id) => found.get(id));
  }
  // Replies this window started, by conversation. Each conversation runs one reply at a time;
  // different conversations run side by side.
  let runs = $state<Record<string, string>>({});
  // Messages waiting for each chat's running reply, oldest first, from the workspace's shared list
  // (src/lib/queue.ts): every device shows them, and the computer running the chat sends them.
  const queued = $derived(queuesByChat(workspace.queuedMessages));
  // Queued messages on their way back to a composer, so each goes back once.
  let takingBack = $state<Record<string, true>>({});
  // The queued message going out now to a Claude reply that only waits for background work, by
  // conversation, and the idle stretch in which each such reply refused one, by run.
  let takingOver = $state<Record<string, string>>({});
  let takeOverRefused = $state<Record<string, number>>({});
  // The idle stretch each reply this window follows reported last, by run: null once a turn
  // started. A synced copy of the saved field can lag behind, or lack it on an older relay.
  let heardWaits = $state<Record<string, number | null>>({});
  function hearWait(runId: string, event: RunEvent) {
    if (event.kind === 'backgroundwait')
      heardWaits[runId] = Number.isSafeInteger(event.wait) && event.wait! > 0 ? event.wait! : null;
  }
  // Questions Claude is still writing in the replies this window follows, by run. They change
  // nothing saved: the recorded question replaces each one.
  let questionDrafts = $state<Record<string, QuestionDraft[]>>({});
  /** Whether the event only drafts a question, after applying it to the run's drafts. */
  function hearDraft(runId: string, event: RunEvent) {
    const drafts = applyQuestionDraft(questionDrafts[runId], event);
    if (drafts) questionDrafts[runId] = drafts;
    return event.kind === 'questiondraft';
  }
  // Whether a running reply only waits for background work, as this window last heard.
  function waitsForWork(m: Message) {
    const heard = m.runId ? heardWaits[m.runId] : undefined;
    return m.status === 'running' && !!(heard === undefined ? m.backgroundWait : heard);
  }
  // The steer each running reply has yet to take, by run, as written: the composer holds it until
  // then.
  let steeringPending = $state<Record<string, string>>({});
  let steeringAttempt: { runId: string; key: string; id: string } | undefined;
  // How wide the interface's font writes the word beside Steer's icon (styles.css).
  let steerWord = $state(0);
  // Every file the open chat's replies show, connected in one viewer that steps through them, and
  // the images their calls returned, which it steps through call by call.
  const shownFiles = provideFileViewer();
  // The artifact and the sub-agent each chat shows, by conversation. A side panel stays with its
  // chat while another chat, Connections or Settings is shown (`src/lib/side-panels.ts`).
  let artifactViews = $state<Record<string, ShownArtifact>>({});
  let subagentViews = $state<Record<string, SubagentView>>({});
  // Which artifacts each chat's latest reply may open by itself.
  let replyOpens = createReplyOpens();
  // What the window recalls of each chat it showed, by conversation (`src/lib/chat-recall.ts`):
  // where the reader was reading, what they opened in it and where its side panels were scrolled.
  const recalls = new Map<string, ChatRecall>();
  function recallOf(chat: string) {
    let recall = recalls.get(chat);
    if (!recall) recalls.set(chat, (recall = new Map()));
    return recall;
  }
  provideRecall(() => untrack(() => (activeId ? recallOf(activeId) : undefined)));
  // The chat on screen, whose panel shows.
  const panelChat = $derived(view === 'chat' ? activeId : null);
  const artifactView = $derived(panelChat ? artifactViews[panelChat] : undefined);
  const subagentView = $derived(panelChat ? subagentViews[panelChat] : undefined);
  // The room a side panel and the chat beside it share, as last laid out.
  let chatRoom = $state(0);
  function measureRoom(workspace: HTMLElement) {
    const measure = () => (chatRoom = panelRoom(workspace));
    const observer = new ResizeObserver(measure);
    observer.observe(workspace);
    measure();
    return () => observer.disconnect();
  }
  // Whether a panel has that room on screen. A workflow's graph and a comparison's runs fill it.
  const roomBeside = $derived.by(
    () => !graphFirst && !comparisonGrid && docks(viewportWidth, chatRoom),
  );
  // An artifact its reply opened beside the chat shows only there, until the reader opens it.
  const shownArtifact = $derived(artifactView?.beside && !roomBeside ? undefined : artifactView);
  $effect(() => {
    const shown = panelChat;
    untrack(() => leaveChats(artifactViews, subagentViews, shown).forEach(letBack));
  });
  // A visual or an artifact page shown again under its id shows its latest revision.
  $effect(() => {
    const opened = artifactView;
    if (!opened) return;
    // A claude.ai artifact published again loads again, by whichever reply and device.
    if ('page' in opened) return followPage(opened, active?.messages ?? []);
    for (const message of active?.messages ?? []) {
      const latest = opened.artifact.visualization
        ? message.visualizations?.find((v) => `${message.id}:visual:${v.id}` === opened.artifact.id)
        : message.artifacts?.find((a) => recordArtifact(message.id, a).id === opened.artifact.id);
      if (latest && latest.revision > (opened.artifact.revision ?? 0))
        opened.artifact = {
          ...opened.artifact,
          title: latest.title,
          source: latest.source,
          revision: latest.revision,
        };
    }
  });
  /**
   * The reader `opened` something else in the place of the artifact the chat on screen shows: the
   * chat's reply leaves that away until they close what they opened, or write again.
   */
  function putAway(opened?: string) {
    const reply = active?.messages.findLast((m) => m.role === 'assistant');
    if (panelChat && reply && shownArtifact && shownId(shownArtifact) !== opened)
      replyOpens.putAway(panelChat, reply.id, shownId(shownArtifact));
    if (panelChat && opened) replyOpens.reopened(panelChat, opened);
  }
  function openArtifact(artifact: Artifact, mode: 'modal' | 'panel' = 'modal') {
    if (!activeId) return;
    putAway(artifact.id);
    artifactViews[activeId] = { artifact, mode, focus: true };
    // One panel at a time sits beside the chat.
    if (mode === 'panel') delete subagentViews[activeId];
  }
  // What the reader closed holds nothing back: the reply's next version of any artifact opens. A
  // sub-agent they opened in an artifact's place still does while it stands beneath what closed.
  function letBack(chat: string) {
    if (!subagentViews[chat]) replyOpens.letBack(chat);
  }
  function closeArtifact(chat: string) {
    closeShown(artifactViews, chat);
    letBack(chat);
  }
  function closeSubagent(chat: string) {
    delete subagentViews[chat];
    letBack(chat);
  }
  // The account whose claude.ai session shows an artifact inside the window, where it shows them.
  const pageAccount = (connectionId: string | undefined) =>
    claudePagesInApp()
      ? workspace.fleet.connections.find((c) => c.id === connectionId)?.accountId
      : undefined;
  /**
   * Opens a claude.ai artifact inside the window, in the claude.ai session of the account whose
   * reply published it (`src-tauri/src/claude_pages.rs`); elsewhere it opens in the browser.
   * The artifact a chat already shows stays as the reader left it.
   */
  function openPage(chat: string, page: PublishedArtifact, connectionId: string | undefined) {
    const account = pageAccount(connectionId);
    if (!account) {
      void openLink(page.url).catch(() => {});
      return;
    }
    putAway(page.id);
    const shown = artifactViews[chat];
    if (shown && shownId(shown) === page.id) {
      shown.focus = true;
      delete shown.beside;
      return;
    }
    // Its link shows the latest version, whichever reply's card opened it.
    const newest = newestPage(active?.id === chat ? active.messages : [], page.id);
    artifactViews[chat] = {
      page: newest ? { ...newest.page } : page,
      version: newest?.version ?? '',
      account,
      load: crypto.randomUUID(),
      mode: 'panel',
      focus: true,
    };
    delete subagentViews[chat];
  }
  /**
   * Shows an artifact a chat's reply made, changed or opened (requested 2026-12-06,
   * `src/lib/side-panels.ts`), wherever the reader is: beside its own chat, which has it there
   * when it is shown again, without taking focus. A window without that room shows it over the
   * chat, as its card does, only while the reader follows the reply there and does nothing else.
   */
  function openReported(chat: string, reported: Reported) {
    // A workflow's agents open nothing for a reader, and nobody looks at a server's window.
    if (installation?.server || workflows.readOnly(chat)) return;
    const stays = panelChat === chat && !roomBeside;
    if (stays && subagentShown) return;
    const over =
      stays &&
      desktop() &&
      !graphFirst &&
      !comparisonGrid &&
      nearBottom &&
      !draftFilled &&
      !document.querySelector('dialog[open]:not(#artifact-viewer, #claude-page-viewer)');
    const before = artifactViews[chat];
    showOpened(
      artifactViews,
      subagentViews,
      chat,
      { ...reported, mode: 'panel', focus: false, ...(over ? {} : { beside: true }) },
      stays && !!shownArtifact,
    );
    // What the reader had opened there gave way to it.
    if (artifactViews[chat] !== before) letBack(chat);
  }
  /**
   * Adds what an event of a reply reports to its message, and shows the artifact it asks for.
   * A reply that runs `here` reports again what its message holds once the window reloaded, while
   * the synced copy of one another computer runs can be ahead of its events. Only a reply `sent`
   * from this window opens the browser, where the window shows no claude.ai artifacts.
   */
  function applyReported(
    conversation: Conversation,
    reply: Message,
    event: RunEvent,
    { here, sent }: { here: boolean; sent: boolean },
  ) {
    const chat = conversation.id;
    // The reader wrote to the reply, which may show them again what they had put away.
    if (
      event.kind === 'steering' ||
      (event.kind === 'question' && event.question?.status === 'answered')
    )
      replyOpens.letBack(chat);
    if (event.kind === 'artifact' && event.artifact) {
      const { id, revision } = event.artifact;
      const record = () => reply.artifacts?.find((a) => a.id === id);
      const held = here ? record()?.revision : 0;
      applyRunEvent(reply, event);
      const kept = record();
      const artifact = kept && recordArtifact(reply.id, kept);
      if (artifact && replyOpens.opens(chat, reply.id, artifact.id, revision, held))
        openReported(chat, { artifact });
      return;
    }
    if (event.kind !== 'publishedartifact' || !event.publishedArtifact)
      return applyRunEvent(reply, event);
    const { id, revision } = event.publishedArtifact;
    const held = reply.publishedArtifacts?.find((card) => card.id === id)?.revision ?? 0;
    const before = event.live ? newestPage(conversation.messages, id)?.version : undefined;
    applyRunEvent(reply, event);
    const isNews = replyOpens.isNews(chat, reply.id, id, revision, here ? held : 0);
    if (isNews && !event.live) renewElsewhere(artifactViews, chat, id);
    const newest = newestPage(conversation.messages, id);
    if (!newest) return;
    // A page that follows what is written to it stays loaded, if it showed all there was before.
    const shown = artifactViews[chat];
    if (
      event.live &&
      revision === held + 1 &&
      shown &&
      'page' in shown &&
      shown.page.id === id &&
      shown.version === before
    ) {
      shown.page = { ...newest.page };
      shown.version = newest.version;
    }
    if (!event.open || !isNews || !replyOpens.mayOpen(chat, reply.id, id)) return;
    const account = pageAccount((reply.settings ?? conversation.settings).connectionId);
    if (account)
      openReported(chat, {
        page: { ...newest.page },
        version: newest.version,
        account,
        load: crypto.randomUUID(),
      });
    else if (sent) openInBrowser(chat, newest.page);
  }
  /** Shows the page a completed reply delivered as a card of its text, as one its tools made. */
  function openDelivered(chat: string, reply: Message) {
    if (reply.publishedArtifacts?.length || reply.artifacts?.length || reply.settings?.outputSchema)
      return;
    const artifact = deliveredPage(reply);
    if (artifact && replyOpens.opens(chat, reply.id, artifact.id, 1))
      openReported(chat, { artifact });
  }
  // The claude.ai sessions of accounts whose artifacts no chat shows close.
  const pageAccounts = $derived(
    [
      ...new Set(
        Object.values(artifactViews).flatMap((shown) => ('page' in shown ? [shown.account] : [])),
      ),
    ]
      .sort()
      .join(' '),
  );
  let pagesShown = false;
  $effect(() => {
    const keep = pageAccounts ? pageAccounts.split(' ') : [];
    if (keep.length) pagesShown = true;
    else if (!pagesShown) return;
    untrack(() => void closeClaudePages(keep).catch(() => {}));
  });
  function showArtifactAs(chat: string, mode: 'modal' | 'panel') {
    const opened = artifactViews[chat];
    if (!opened) return;
    opened.mode = mode;
    delete opened.beside;
    if (mode !== 'panel') return;
    // It takes the place of what waited behind it, and of a sub-agent.
    delete opened.behind;
    delete subagentViews[chat];
  }
  /** Opens a chat with one of its sub-agents beside it, as a row under the chat's own does. */
  function openChatSubagent(chat: Conversation, agent: WorkingSubagent) {
    if (!chatShown(chat)) openConversation(chat);
    sidebarOpen = false;
    openSubagent(agent.messageId, agent.id);
  }
  function openSubagent(messageId: string, agentId: string) {
    if (!activeId) return;
    if (artifactViews[activeId]?.mode === 'panel') {
      putAway();
      delete artifactViews[activeId];
    }
    subagentViews[activeId] = { messageId, agentId, focus: true };
  }
  // A deleted chat's panels close, and the window forgets what it recalled of it.
  function forgetChat(chat: string) {
    delete artifactViews[chat];
    delete subagentViews[chat];
    replyOpens.forget(chat);
    recalls.delete(chat);
    chatCalls.heard([chat]);
  }
  // Conversations whose reply this window is stopping.
  let stopping = $state<Record<string, boolean>>({});
  let editorOpen = $state(false);
  let contextOpen = $state(false);
  // The time report of a chat, opened on one of its replies or on the whole of it.
  let timeReportOpen = $state<{ chat: string; reply?: string } | null>(null);
  // This computer's reservations, now and past (src/lib/components/ReservationsDialog.svelte).
  let reservationsOpen = $state(false);
  let deletion = $state<{
    type: 'conversation' | 'draft';
    id: string;
    name: string;
    trigger: HTMLButtonElement;
  } | null>(null);
  let deleting = $state(false);
  let deletionError = $state('');
  // What goes with the worktree of the chat to be deleted: unread yet, what it holds, or unknown.
  // `again`: it asked anew, which it does once, since something may go on writing there.
  let deletionWork = $state<{
    chat: string;
    held?: HeldWork;
    unknown?: boolean;
    again?: boolean;
  } | null>(null);
  let conversationMenu = $state<{
    id: string;
    scratch?: boolean;
    trigger: HTMLButtonElement;
    x: number;
    y: number;
    // Opened by a touch, it also moves the chat within its list.
    order?: OrderList;
  } | null>(null);
  // A folder's or computer's menu, held open on a touch screen to move it.
  let headingMenu = $state<{
    name: string;
    trigger: HTMLButtonElement;
    x: number;
    y: number;
    order: OrderList;
  } | null>(null);
  const menuConversation = $derived(
    conversationMenu?.scratch
      ? undefined
      : workspace.conversations.find((c) => c.id === conversationMenu?.id),
  );
  const menuScratch = $derived(
    conversationMenu?.scratch ? scratches.find((s) => s.id === conversationMenu?.id) : undefined,
  );
  const deletingConversation = $derived(
    deletion?.type === 'conversation'
      ? workspace.conversations.find((c) => c.id === deletion?.id)
      : undefined,
  );
  let touchMenuTimer: ReturnType<typeof setTimeout> | undefined;
  let touchMenuOrigin: { x: number; y: number } | undefined;
  let longPressedConversation: string | undefined;
  let longPressedHeading: EventTarget | undefined;
  let composerInput = $state<HTMLTextAreaElement>();
  let chatScroll = $state<HTMLDivElement>();
  let chatColumn = $state<HTMLDivElement>();
  let chatSpace = $state<HTMLDivElement>();
  let composerArea = $state<HTMLDivElement>();
  let virtualSpace: VirtualSpace | undefined;
  let nearBottom = true;
  // The conversation's height when the chat last followed its end or the reader moved.
  let followedHeight = 0;
  // What the reader was reading when their chat came back above its end. Content that sizes
  // itself later grows around it without moving it, until the reader moves; `place` and `words` wait for
  // the rest of a place that was not all there yet. Meanwhile the browser's own scroll anchoring
  // is off, since its adjustments arrive as scrolls the reader did not make.
  let heldPlace: { anchor: Anchor; place?: ChatPlace; words?: ReadWords } | undefined;
  function holdPlace(held: typeof heldPlace) {
    if (!held !== !heldPlace) chatScroll?.style.setProperty('overflow-anchor', held ? 'none' : '');
    heldPlace = held;
  }
  // Offers a way back to the end while the chat does not follow it and more than a few lines
  // lie below the view.
  let jumpShown = $state(false);
  function showJump() {
    const scroll = chatScroll,
      space = chatSpace;
    jumpShown =
      !nearBottom &&
      !!scroll &&
      !!space &&
      // The virtual space starts where the conversation ends.
      space.getBoundingClientRect().top -
        scroll.getBoundingClientRect().top -
        scroll.clientTop -
        scroll.clientHeight >
        64;
  }
  // Where the chat was last read at or put at, and how far it could scroll then.
  type Position = { scroll: HTMLElement; top: number; range: number };
  let scrolledTo: Position | undefined;
  function positioned(scroll: HTMLElement) {
    scrolledTo = { scroll, top: scroll.scrollTop, range: scrollRange(scroll) };
  }
  // The chat's own size when its observer last ran, which is after a frame's scroll events.
  let seenSize: { scroll: HTMLElement; width: number; height: number } | undefined;
  const resized = (scroll: HTMLElement) =>
    seenSize?.scroll === scroll &&
    (seenSize.width !== scroll.clientWidth || seenSize.height !== scroll.clientHeight);
  // A scroll event arrives a frame after the scroll it reports. When the window becomes
  // narrower or shorter before the event of the chat's own return to its end arrives, as WebKit
  // orders them, the event finds the end moved away though nobody scrolled: reading the
  // position then stopped following, and the resize observers left the chat short of its end.
  // So an event that reports the position the chat was last read at or put at changes nothing.
  // A smooth scroll ends in steps shorter than a pixel where Windows scales the display, so
  // those add up until they are read: passed over one by one, they brought the chat to its very
  // end while it was last read a few pixels above.
  function scrolled() {
    const scroll = chatScroll;
    if (!scroll) return;
    const from = scrolledTo?.scroll === scroll ? scrolledTo : undefined;
    if (from && Math.abs(from.top - scroll.scrollTop) < 1) return;
    // The browser can lay a resized window out more than once, as when a phone is turned, and
    // brings the chat up to an end it has only in between. A chat that follows its end goes to the
    // one it has now.
    if (nearBottom && !glide && resized(scroll)) {
      followEnd(scroll);
      return;
    }
    // A held chat that can no longer scroll as far as it was, as in a window made wider, was brought
    // up to its end by the browser, not by its reader.
    if (heldPlace && from && scrollRange(scroll) < from.top) {
      keepPlace();
      if (!atEnd(scroll)) return;
    }
    positioned(scroll);
    readingPosition(from);
  }
  // Runs after the reader scrolls, `from` where the chat was, expands, or collapses content.
  function readingPosition(from?: Position) {
    holdPlace(undefined);
    if (glide) {
      // The glide's own scrolling keeps the chat following; any other scroll ends it here.
      if (!glide.frame || !chatScroll || !scrolledElsewhere(glide, chatScroll)) return;
      stopGlide();
    }
    const scroll = chatScroll;
    const down = !!from && !!scroll && scroll.scrollTop > from.top;
    // A chat that became shorter was brought up to its end by the browser.
    const shorter = !!from && !!scroll && scrollRange(scroll) < from.range;
    if (!shorter) answerGoal = undefined;
    const hold = virtualSpace?.scrolled() ?? 'free';
    // Scrolling up through held space is a deliberate reading position too. While space
    // holds the position, new content fills it before the chat follows.
    if (hold === 'up') nearBottom = false;
    else if (hold === 'free' && scroll) {
      if (atEnd(scroll)) {
        // The first steps up from the end are still at it, though the reader is leaving. A chat
        // that became shorter brings them up to its end without a scroll of theirs.
        if (!from || down || shorter) nearBottom = true;
      } else if (down && seenEnd.reached(scroll.scrollTop)) {
        // The end they were going to, which has moved on meanwhile.
        followEnd(scroll);
        return;
      }
      // Only follow at the end. A reading position just above it is still deliberate.
      else nearBottom = false;
    }
    if (scroll && !from) positioned(scroll);
    if (nearBottom) answerShown = undefined;
    followedHeight = chatColumn?.getBoundingClientRect().height ?? 0;
    showJump();
  }
  // Follows the end from here on, held space included, which new content fills first.
  function followEnd(scroll: HTMLElement) {
    nearBottom = true;
    answerShown = undefined;
    virtualSpace?.trim();
    stickToEnd(scroll);
    followedHeight = chatColumn?.getBoundingClientRect().height ?? 0;
    showJump();
  }
  // The last message of the open chat as it showed last, by which a reply that ended since is told; the
  // reply whose answer it shows whole at its end, which may yet turn out longer, until its reader goes
  // on; and the one it showed from where its answer begins by itself, until they reach its end.
  let shownLast: LastSeen | undefined;
  let answerGoal: string | undefined;
  let answerShown: string | undefined;
  // Shows what a reply came to from where that begins (`src/lib/answer-top.ts`) in a chat that follows
  // its end, and follows that no more, so that nothing takes it away while it is read. One that shows
  // whole at the chat's end does so there. The first of two is gone to first.
  function showAnswer(scroll: HTMLElement) {
    // What is pressed on the way to a sent message stays where it is until that is let go of.
    if (glide?.held) return false;
    const messages = active?.messages ?? [];
    const ended = endedSince(messages, shownLast);
    shownLast = lastSeen(messages);
    const goal = answerGoal;
    answerGoal = undefined;
    if (!nearBottom || !chatColumn) return false;
    for (const id of goal ? [goal, ...ended] : ended) {
      const place = answerPlace(scroll, chatColumn, id, {
        last: id === shownLast?.id,
        kept: id === goal,
        space: chatSpace?.getBoundingClientRect().height ?? 0,
      });
      if (place === 'whole') answerGoal = id;
      else if (place) {
        answerGoal = undefined;
        answerShown = id;
        stopGlide();
        virtualSpace?.clear();
        nearBottom = false;
        readFrom(scroll, place);
        return true;
      }
    }
    return false;
  }
  // The reader goes to the end, and so past whatever is there by now.
  function passAnswers() {
    answerShown = answerGoal = undefined;
    shownLast = lastSeen(active?.messages ?? []);
  }
  // The chat stands with `anchor` in its place from here on, whatever sizes itself around that. The ends
  // its reader saw until now are none they could be going to.
  function readFrom(scroll: HTMLElement, anchor: Anchor) {
    holdAnchor(scroll, anchor);
    positioned(scroll);
    holdPlace({ anchor });
    seenEnd.clear();
    seenEnd.note(scrollRange(scroll));
    showJump();
  }
  // The end moves on while the reader scrolls to it (`src/lib/seen-end.ts`).
  const seenEnd = createSeenEnd();
  // Returns to the end and follows it again, as scrolling there does.
  function jumpToEnd(event: MouseEvent) {
    nearBottom = true;
    passAnswers();
    jumpShown = false;
    virtualSpace?.clear();
    void scrollToEnd();
    // A key press leaves no button to keep focus on: continue in the composer.
    if (!event.detail) composerInput?.focus();
  }
  // A message sent at the end glides there instead of jumping: each frame covers a share of
  // the distance left, so content arriving meanwhile speeds the glide up rather than making
  // it jump. Until it ends, the paths that keep a followed chat at its end leave the
  // scrolling to it. The reader who turns up, or any scroll the glide did not make, ends it
  // where it is, and so does what they open on the way. A press alone goes nowhere: the glide
  // is `held` under it, so that it meets what it was meant for, and then goes on. So does
  // turning down, which only hastens it.
  let glide:
    | {
        conversation: string;
        frame: number;
        at: number;
        start: number;
        top: number;
        range: number;
        held: boolean;
        hastened: boolean;
      }
    | undefined;
  const scrollRange = (scroll: HTMLElement) => scroll.scrollHeight - scroll.clientHeight;
  // Whether something else scrolled the chat, as find in page does. Content that changes height
  // moves the position by itself: a reply ending during the glide makes the conversation shorter
  // for a moment, which pulls the position up with it, and that is no scroll of the reader's.
  // Content moves it no further than the scroll range changed, so a move beyond that is a scroll
  // even in the frame the content changed, as when find in page jumps while a reply adds a row.
  function scrolledElsewhere(current: NonNullable<typeof glide>, scroll: HTMLElement) {
    const changed = Math.abs(scrollRange(scroll) - current.range);
    const moved = scroll.scrollTop - current.top;
    if (moved > 0 && current.hastened) return false;
    return Math.abs(moved) >= changed + 1;
  }
  const reducedMotion = () =>
    typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
  function stickToEnd(scroll: HTMLElement) {
    if (glide) return;
    scroll.scrollTop = scroll.scrollHeight;
    positioned(scroll);
  }
  function startGlide(conversation: string) {
    if (glide?.conversation !== conversation || glide.frame || !chatScroll) return;
    glide.at = glide.start = performance.now();
    glide.top = chatScroll.scrollTop;
    glide.range = scrollRange(chatScroll);
    glide.frame = requestAnimationFrame(glideFrame);
  }
  function glideFrame(now: number) {
    const current = glide,
      scroll = chatScroll;
    if (!current) return;
    if (!scroll?.isConnected) {
      glide = undefined;
      return;
    }
    if (scrolledElsewhere(current, scroll)) {
      takeOver();
      return;
    }
    const range = scrollRange(scroll);
    if (current.held) {
      current.start += now - current.at;
      current.at = now;
      current.top = scroll.scrollTop;
      current.range = range;
      current.frame = requestAnimationFrame(glideFrame);
      return;
    }
    // What a reply came to meanwhile is gone to from here.
    if (showAnswer(scroll)) return;
    const gap = range - scroll.scrollTop;
    // Output that keeps arriving cannot hold the glide open; following takes over from it.
    if (gap < 1 || now - current.start > 700) {
      glide = undefined;
      stickToEnd(scroll);
      return;
    }
    const share = 1 - Math.exp(-Math.max(0, now - current.at) / 80);
    current.at = now;
    // At least a pixel a frame, so rounding cannot stall the last few.
    scroll.scrollTop += Math.max(gap * share, Math.min(gap, 1));
    current.top = scroll.scrollTop;
    current.range = range;
    current.frame = requestAnimationFrame(glideFrame);
  }
  function stopGlide() {
    if (!glide) return;
    cancelAnimationFrame(glide.frame);
    glide = undefined;
  }
  function takeOver() {
    holdPlace(undefined);
    if (!glide) return;
    stopGlide();
    readingPosition();
  }
  $effect(() => {
    if (!chatScroll || !chatColumn || !chatSpace) return;
    // Expanding or collapsing content keeps the chat in place.
    const space = createVirtualSpace(chatScroll, chatColumn, chatSpace, (grew) => {
      seenEnd.toggled();
      // What one closes on the way to a sent message takes nothing of it out of sight.
      if (glide?.frame && chatScroll && grew < 1) {
        glide.top = chatScroll.scrollTop;
        glide.range = scrollRange(chatScroll);
        return;
      }
      stopGlide();
      readingPosition();
    });
    virtualSpace = space;
    return () => {
      space.destroy();
      if (virtualSpace === space) virtualSpace = undefined;
    };
  });
  $effect(() => {
    void activeId;
    untrack(() => virtualSpace?.clear());
    followedHeight = 0;
    answerShown = answerGoal = undefined;
    // Another chat opens where the reader left it.
    jumpShown = false;
    if (glide && glide.conversation !== activeId) stopGlide();
    untrack(showPlace);
  });
  $effect(() => {
    const scroll = chatScroll;
    if (!scroll) return;
    // Passive, so a busy main thread never delays the start of a scroll.
    const wheel = (event: WheelEvent) => {
      if (event.ctrlKey || !event.deltaY) return;
      if (event.deltaY > 0) return hasten();
      takeOver();
      // A chat that fits its view goes nowhere.
      if (scroll.scrollTop > 0) nearBottom = false;
    };
    const hasten = () => {
      holdPlace(undefined);
      if (glide) glide.hastened = true;
    };
    const press = (event: PointerEvent) => {
      // The scrollbar goes where its reader takes it.
      if (event.target === scroll && event.offsetX >= scroll.clientWidth) return takeOver();
      holdPlace(undefined);
      if (glide) glide.held = true;
    };
    const release = () => {
      if (glide) glide.held = false;
    };
    // One that came up where the page does not hear of it.
    const moved = (event: PointerEvent) => {
      if (glide?.held && !event.buttons) release();
    };
    // The browser scrolls with that finger from here on, or drags what a mouse took.
    const taken = (event: PointerEvent) => {
      if (event.pointerType === 'mouse') release();
      else if (glide?.held) takeOver();
    };
    const key = (event: KeyboardEvent) => {
      const way = scrollsBy(event, scroll);
      if (way === 'up') takeOver();
      else if (way === 'down') hasten();
      else holdPlace(undefined);
    };
    scroll.addEventListener('wheel', wheel, { passive: true });
    scroll.addEventListener('pointerdown', press, { passive: true });
    scroll.addEventListener('keydown', key);
    window.addEventListener('pointerup', release);
    window.addEventListener('blur', release);
    window.addEventListener('pointermove', moved, { passive: true });
    window.addEventListener('pointercancel', taken);
    // A wheel turned up inside a long output, or space held below the end, can leave the chat at
    // its end without following it. Asking to go down there follows it again.
    const unwatch = watchReader(scroll, seenEnd, () => {
      if (!atEnd(scroll)) return;
      answerGoal = undefined;
      if (!nearBottom) followEnd(scroll);
    });
    return () => {
      scroll.removeEventListener('wheel', wheel);
      scroll.removeEventListener('pointerdown', press);
      scroll.removeEventListener('keydown', key);
      window.removeEventListener('pointerup', release);
      window.removeEventListener('blur', release);
      window.removeEventListener('pointermove', moved);
      window.removeEventListener('pointercancel', taken);
      unwatch();
      stopGlide();
    };
  });
  $effect(() => {
    const scroll = chatScroll,
      area = composerArea;
    if (!scroll || !area) return;
    let height = 0;
    const observer = new ResizeObserver(() => {
      const next = scroll.clientHeight;
      seenSize = { scroll, width: scroll.clientWidth, height: next };
      if (next === height) return;
      // Usage details open over the conversation, so they must fit in what remains of it.
      area.style.setProperty('--chat-height', `${next}px`);
      // A growing draft, a smaller window or a phone keyboard shortens the chat from below.
      // While following, keep its end in view instead of pushing it under the composer.
      if (next < height && nearBottom) {
        virtualSpace?.trim();
        stickToEnd(scroll);
      }
      height = next;
      seenEnd.note(scrollRange(scroll));
      showJump();
    });
    observer.observe(scroll);
    return () => observer.disconnect();
  });
  $effect(() => {
    const scroll = chatScroll,
      column = chatColumn;
    if (!scroll || !column) return;
    // Content that sizes itself after it renders, such as a visual reporting its height, grows
    // the conversation below the reader. While following, keep its end in view. A toggle updates
    // following in an animation frame, before resize observers run, so what it reveals is not
    // followed.
    let height = 0;
    const observer = new ResizeObserver(() => {
      const next = column.getBoundingClientRect().height;
      const grew = next > height;
      height = next;
      if (grew && nearBottom) {
        // An answer that showed whole may not any more.
        if (!answerGoal || !showAnswer(scroll)) {
          virtualSpace?.trim();
          stickToEnd(scroll);
        }
        followedHeight = next;
      } else if (heldPlace && !nearBottom) keepPlace();
      seenEnd.note(scrollRange(scroll));
      // Replies arriving below a reading position move the end away without a scroll.
      showJump();
    });
    observer.observe(column);
    return () => observer.disconnect();
  });
  // Another chat, a new one, Connections, Settings, a screen or a workflow replaces the chat on
  // screen, so the window recalls where its reader was before it goes (requested 2026-11-03):
  // nowhere at its end, followed or not, else the place being read.
  let placedChat: string | null = null;
  $effect.pre(() => {
    const next = panelChat;
    untrack(() => {
      const left = placedChat;
      placedChat = next;
      if (!left || left === next) return;
      const scroll = chatScroll,
        column = chatColumn;
      // The reader is where they scrolled to, though the browser has yet to report it.
      if (scroll?.isConnected) scrolled();
      // A place whose rest had not arrived yet stays the one to come back to.
      const waiting = !!heldPlace?.place;
      holdPlace(undefined);
      if (!scroll?.isConnected || !column || waiting) return;
      // A chat deleted while shown is forgotten.
      if (!workspace.conversations.some((c) => c.id === left)) return;
      const place = nearBottom || atEnd(scroll) ? undefined : readPlace(scroll, column);
      const recall = recalled(recallOf(left), 'chat');
      const words = place && shownLast?.running && readWords(scroll, column, shownLast.id);
      recall.set('place', place);
      recall.set('last', shownLast);
      recall.set('answered', answerShown);
      recall.set('words', words || undefined);
    });
  });
  // Shows the words its reader was at where they were. Whether they are there.
  function readOn(words: ReadWords) {
    const scroll = chatScroll,
      column = chatColumn;
    const anchor = column && sameWords(column, words);
    if (!scroll || !anchor) return false;
    nearBottom = false;
    readFrom(scroll, anchor);
    return true;
  }
  // Shows the chat on screen as the reader left it in this window: at the place they were
  // reading above its end, or else at its end, following it, where a reply that ended since shows
  // from where its answer begins.
  function showPlace() {
    const scroll = chatScroll,
      column = chatColumn;
    if (!scroll || !column) return;
    holdPlace(undefined);
    seenEnd.clear();
    const recall = recalled((activeId && recalls.get(activeId)) || undefined, 'chat');
    const place = view === 'chat' ? recall.get<ChatPlace>('place') : undefined;
    const found = place && findPlace(scroll, column, place);
    shownLast = lastSeen(active?.messages ?? []);
    if (!found) {
      nearBottom = true;
      shownLast = recall.get<LastSeen>('last') ?? shownLast;
      void scrollToEnd();
      return;
    }
    answerShown = recall.get<string>('answered');
    const words = recall.get<ReadWords>('words');
    if (words && readOn(words)) return;
    holdAnchor(scroll, found.anchor);
    readingPosition();
    if (found.complete) {
      if (!nearBottom) holdPlace({ anchor: found.anchor });
      return;
    }
    // The rest of the place arrives later, so the chat waits for it, even at an end it reached
    // without it.
    nearBottom = false;
    showJump();
    holdPlace({ anchor: found.anchor, place, words });
  }
  // Without scroll anchoring, as in WebKit, content above the place that sizes itself after the
  // chat came back would move the reader. What the place was in can arrive later too, as when
  // the Viewer reads a chat it holds light whole again.
  function keepPlace() {
    const scroll = chatScroll,
      column = chatColumn;
    if (!scroll || !column || !heldPlace) return;
    const words = heldPlace.words && sameWords(column, heldPlace.words);
    const found = !words && heldPlace.place && findPlace(scroll, column, heldPlace.place);
    if (words) holdPlace({ anchor: words });
    else if (found && found.complete) holdPlace({ anchor: found.anchor });
    if (!heldPlace.anchor.element.isConnected) {
      holdPlace(undefined);
      return;
    }
    const top = scroll.scrollTop;
    if (!holdAnchor(scroll, heldPlace.anchor)) return;
    seenEnd.moved(scroll.scrollTop - top);
    positioned(scroll);
  }
  // The chat mounts again at its top, as after Connections or Settings.
  $effect(() => {
    if (!chatScroll || !chatColumn) return;
    untrack(showPlace);
  });
  let saveQueue = Promise.resolve();
  const active = $derived(workspace.conversations.find((c) => c.id === activeId));
  // Which message is last, and how far it is: a reply tells its answer, which was the last comment of its
  // work until then, and ends.
  const lastStage = $derived.by(() => {
    const last = active?.messages.at(-1);
    return `${last?.id} ${last?.status} ${last?.blocks.at(-1)?.type === 'markdown'}`;
  });
  // Runs before the page shows that. The reader is where they scrolled to, though the browser has yet to
  // report it, and whoever reads in the words of the reply reads on in them.
  $effect.pre(() => {
    void lastStage;
    untrack(() => {
      const scroll = chatScroll;
      if (!shownLast?.running || !scroll?.isConnected || !chatColumn) return;
      scrolled();
      const top = scroll.scrollTop;
      const words = !nearBottom && readWords(scroll, chatColumn, shownLast.id);
      void tick().then(() => {
        // What folds as a reply ends brings the chat up, though as much can come below it in the same go:
        // on the way to a sent message that is no scroll of the reader's (`scrolledElsewhere`).
        if (glide) glide.top += scroll.scrollTop - top;
        if (words) readOn(words);
      });
    });
  });
  // On a phone an open chat's composer rests as one line while nobody writes in it, leaving the
  // conversation the room (pull request #4). The button that sends its draft or stops the reply
  // stays beside the line, and the usage bars below it without their labels (requested 2026-12-08);
  // the tools, Steer, Model and Reasoning wait until it opens. Its field opens it; a click
  // elsewhere, outside dialogs and popovers, or a message that went out with a button rests it.
  let composerOpen = $state(false);
  const composerAtRest = $derived(mobile && !!active && !composerOpen);
  // A tap on the resting line goes on with its draft. The line shows only how the draft starts, so
  // the caret goes to its end, not to where the finger was.
  function openComposer() {
    const input = composerInput;
    if (!input) return;
    composerOpen = true;
    // Within the tap itself: a phone opens its keyboard for no later focus.
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
    void tick().then(() => (input.scrollTop = input.scrollHeight));
  }
  $effect(() => {
    // The open field was scrolled to its caret in a long draft; at rest the draft's start shows.
    if (composerAtRest && composerInput && prompt) composerInput.scrollTo(0, 0);
  });
  // Rests the composer once a message went out with a button, which took focus and the keyboard
  // from the field; a command, or a draft that stayed, leaves it as it was.
  function restAfterSending() {
    const focused = document.activeElement;
    if (!mobile || focused === composerInput) return false;
    composerOpen = false;
    if (focused instanceof HTMLElement && composerArea?.contains(focused)) focused.blur();
    return true;
  }
  const restComposer = (event: MouseEvent) => {
    if (!composerOpen || !composerArea || composerArea.contains(document.activeElement)) return;
    // The path the click took, which a control that removes itself when clicked (an option
    // closing its list, Send turning into Stop) has already left.
    const path = event.composedPath();
    if (path.includes(composerArea)) return;
    const apart = 'dialog, .modal-backdrop, [popover]';
    if (path.some((node) => node instanceof Element && node.matches(apart))) return;
    composerOpen = false;
  };
  // The scratch chat shown, while no conversation is: a new chat, or a workflow chat.
  const currentScratch = $derived(!active ? scratches.find((s) => s.id === scratchId) : undefined);
  // New chats whose start is being prepared (`prepareStart`), by scratch chat; one given up is no
  // longer here.
  let starting = $state<Record<string, { id: string; status: string; apart: boolean }>>({});
  const startingHere = $derived(active ? undefined : starting[scratchId]);
  const subagentReply = $derived(
    subagentView ? active?.messages.find((m) => m.id === subagentView.messageId) : undefined,
  );
  // The side panel closes when its reply no longer holds the sub-agent, as after a rewind.
  const subagentShown = $derived(
    !!subagentView &&
      !!subagentReply &&
      !!findSubagent(replyTools(subagentReply), subagentView.agentId),
  );
  // The sub-agents and background work of replies a running reply took over, which it waits
  // for while they run.
  const carriedWork = $derived(active ? carriedSubagents(active.messages) : undefined);
  // The open chat's latest reply, which lists the background work the chat still runs, so a
  // monitor its sidebar row shows is found where the chat ends.
  const activeLatestReply = $derived(active ? latestReply(active.messages) : undefined);
  // The shells a console on this computer runs for the open chat, which is where its code
  // blocks offer Run in console. A chat another computer runs, and the Viewer, only copy them.
  const consoles = $derived(
    desktop() ? consoleShells(workspace.fleet, installation, active).join(' ') : '',
  );
  function codeBlockClick(event: MouseEvent) {
    // An artifact a reply shows in place of its code opens in the viewer or beside the chat.
    const card = artifactCardAction(event.target);
    if (card) {
      if (card.button.closest('a')) {
        event.preventDefault();
        event.stopPropagation();
      }
      openArtifact(card.artifact, card.mode);
      return;
    }
    const action = codeBlockAction(event.target);
    if (!action) return;
    // A block's controls never follow a link a reply wrapped around the block.
    if (action.button.closest('a')) {
      event.preventDefault();
      event.stopPropagation();
    }
    const chat = active;
    void performCodeBlockAction(action, (shell, code) => {
      if (!chat) throw new Error('Open the chat this code belongs to, then run it again.');
      return runInConsole(chat.settings, chat.id, chat.location, shell, code);
    });
  }
  const selectedSettings = $derived(active?.settings ?? draftSettings);
  const imagesSupported = $derived(supportsImages(selectedSettings.provider));
  const selectedLocation = $derived(
    locationPending ? undefined : active ? active.location : draftLocation,
  );
  // The open chat's instruction files and their sizes, read on this computer without its CLI, so
  // the Model context button carries a badge while one is large and its warning is not dismissed
  // (src/lib/instruction-size.ts). Model context's own readings count too, also from
  // another computer, whose files this window reads only there.
  let instructionChecks = $state.raw<Record<string, { snapshot: ContextSnapshot; at: number }>>(
    {},
  );
  const contextLocation = $derived(selectedLocation?.path ? selectedLocation : undefined);
  const contextSelection = $derived({
    provider: selectedSettings.provider,
    model: selectedSettings.model,
    connectionId: selectedSettings.connectionId,
    conversationId: active?.id,
    forked: active?.forked,
  });
  const instructionKey = $derived(contextKey(contextSelection, contextLocation));
  function noteInstructions(key: string, snapshot: ContextSnapshot) {
    const kept = Object.entries(instructionChecks).filter(([known]) => known !== key);
    instructionChecks = Object.fromEntries([
      ...kept.slice(-31),
      [key, { snapshot, at: Date.now() }],
    ]);
  }
  $effect(() => {
    const key = instructionKey;
    const selection = contextSelection;
    const location = contextLocation;
    // Read where its computer is known, which can come after the chat shows.
    if (!loaded || locationPending || (!selectedLocation && !active)) return;
    if (!runsHere(selection.connectionId)) return;
    untrack(() => {
      const known = instructionChecks[key];
      // Read again after a few minutes, as the files can change.
      if (known && Date.now() - known.at < 2 * 60_000) return;
      readInstructionFiles(selection, location).then(
        (snapshot) => snapshot && noteInstructions(key, snapshot),
        () => {},
      );
    });
  });
  // The project folder, which a chat in a git worktree was started in.
  const selectedFolder = $derived(active ? projectLocation(active) : selectedLocation);
  const computers = $derived(computerViews(workspace.fleet));
  function locationComputerId(location: ChatLocation) {
    const environment = locationExecutionEnvironment(workspace.fleet, location);
    return environment ? computerViewId(environment) : location.computerId;
  }
  const selectedComputerId = $derived(
    selectedLocation ? locationComputerId(selectedLocation) : draftComputerId,
  );
  const selectedComputer = $derived(computers.find((c) => c.id === selectedComputerId));
  const selectedComputerOffline = $derived(
    !!selectedComputer && !computerOnline(selectedComputer.id),
  );
  const computerEnvironments = $derived(
    computerFolderEnvironments(workspace.fleet, selectedComputerId),
  );
  const selectedExecutionEnvironment = $derived(
    selectedComputer?.environments.find(
      (e) =>
        e.id ===
        (selectedLocation
          ? locationExecutionId(selectedLocation)
          : selectedConnection?.environmentId),
    ) ?? selectedComputer?.environments[0],
  );
  const savedLocations = $derived(knownLocations(workspace, selectedComputerId));
  const standaloneChoice = $derived(standaloneLocation(selectedComputerId));
  const scopedConnections = $derived(
    selectedLocation
      ? locationConnections(workspace.fleet, selectedLocation)
      : workspace.fleet.connections.filter((c) =>
          selectedComputer?.environments.some((e) => e.id === c.environmentId),
        ),
  );
  const availableProviders = $derived(
    providerIds.filter((provider) =>
      scopedConnections.some(
        (c) =>
          workspace.fleet.accounts.find((a) => a.id === c.accountId)?.provider === provider &&
          canChooseConnection(c.id),
      ),
    ),
  );
  // Every account's color: those the workspace keeps, and one for each account that has none
  // yet, which is saved so the account keeps it on every device.
  const assignedColors = $derived(
    assignAccountColors(
      workspace.accountColors,
      workspace.fleet.accounts,
      workspace.fleet.connections,
    ),
  );
  const colorsByAccount = $derived(accountColorIndex(assignedColors));
  $effect(() => {
    const assigned = assignedColors;
    if (!loaded || assigned === workspace.accountColors) return;
    untrack(() => {
      workspace.accountColors = assigned;
      void persistSettings().catch(() => {});
    });
  });
  /** The color of the account a connection signs in to, as styles read it. */
  function connectionColor(connectionId: string | undefined) {
    const connection = workspace.fleet.connections.find((c) => c.id === connectionId);
    return connection
      ? accountColorValue(colorsByAccount.get(connection.accountId)?.color)
      : undefined;
  }
  // The account of each connection as a chat's row marks it: its color and its name.
  const rowAccounts = $derived(
    new Map(
      workspace.fleet.connections.map((connection) => [
        connection.id,
        {
          color: accountColorValue(colorsByAccount.get(connection.accountId)?.color),
          name: workspace.fleet.accounts.find((a) => a.id === connection.accountId)?.name,
        },
      ]),
    ),
  );
  /** The model and account a chat's row marks, named for its description. */
  function rowUses(c: Conversation, running: Message | undefined) {
    const uses = chatUses(c, running);
    const account = uses.connectionId ? rowAccounts.get(uses.connectionId) : undefined;
    return {
      mark: modelMark(uses.provider, uses.model),
      color: account?.color,
      label: [uses.model, account?.name].filter(Boolean).join(' · '),
    };
  }
  const agentOptions = $derived.by(() => {
    const preview = !desktop() && !paired && !selectedComputer;
    return providerIds.flatMap((provider) => {
      // A saved chat keeps its agent; only that agent's accounts on its computer are offered.
      if (active && provider !== selectedSettings.provider) return [];
      const candidates = scopedConnections.filter(
        (c) =>
          workspace.fleet.accounts.find((a) => a.id === c.accountId)?.provider === provider &&
          (canChooseConnection(c.id) || (!!active && c.id === selectedSettings.connectionId)),
      );
      // Saved chats retain their fixed agent; drafts only offer this computer's available CLIs.
      if (!preview && !candidates.length && !(active && provider === selectedSettings.provider))
        return [];
      const base = { mark: providers[provider].mark, color: providers[provider].color };
      // An account to sign in to says so, and choosing it also opens Connections at it.
      const signIn = (attention: boolean) => ({
        attention,
        title: attention ? 'Choosing this account opens Connections to sign in to it' : undefined,
      });
      if (candidates.length > 1)
        return candidates.map((c) => {
          const attention = needsSignIn(c.id);
          return {
            ...base,
            id: `connection:${c.id}`,
            provider,
            connectionId: c.id,
            name: `${providers[provider].name} · ${workspace.fleet.accounts.find((a) => a.id === c.accountId)?.name ?? 'Account'}`,
            // Named accounts are marked in their own color, in the list and on the trigger.
            fill: connectionColor(c.id),
            detail: attention
              ? 'Sign-in needed'
              : connectionStatus(c.id)?.installed
                ? undefined
                : canChooseConnection(c.id)
                  ? 'Checking availability…'
                  : 'Unavailable connection',
            ...signIn(attention),
          };
        });
      const attention = candidates.length === 1 && needsSignIn(candidates[0].id);
      return [
        {
          ...base,
          id: provider,
          provider,
          connectionId: candidates[0]?.id,
          name: providers[provider].name,
          fill: undefined,
          detail:
            selectedLocation && !availableProviders.includes(provider)
              ? 'Unavailable on this computer'
              : candidates.some((c) => !connectionStatus(c.id))
                ? 'Checking availability…'
                : attention
                  ? 'Sign-in needed'
                  : undefined,
          ...signIn(attention),
        },
      ];
    });
  });
  const selectedAgentOption = $derived(
    agentOptions.find(
      (option) =>
        option.provider === selectedSettings.provider &&
        option.connectionId === selectedSettings.connectionId,
    )?.id ?? (active ? selectedSettings.provider : ''),
  );
  // The selected account when the picker names it, with the color that marks it.
  const selectedAccount = $derived.by(() => {
    const option = agentOptions.find((option) => option.id === selectedAgentOption);
    return option?.fill ? { name: option.name, mark: option.mark, color: option.fill } : undefined;
  });
  let agentPickerOpen = $state(false);
  // Opening the Agent picker checks the sign-in of the Claude and Codex accounts it lists on
  // this computer.
  $effect(() => {
    if (!agentPickerOpen) return;
    untrack(() => {
      void recheckConnections(
        agentOptions.flatMap((option) => (option.connectionId ? [option.connectionId] : [])),
      );
    });
  });
  // While open, it reads the usage of every account it lists that can be read, also one whose
  // check finishes meanwhile, for the bars beside them. A reading renews a Claude login and so
  // also finds one that expired since; readings are kept for a minute, so reopening stays cheap.
  const readableAccounts = $derived(
    agentPickerOpen
      ? agentOptions.flatMap(({ provider, connectionId }) =>
          connectionId && canQueryConnection(connectionId, provider)
            ? [{ provider, connectionId }]
            : [],
        )
      : [],
  );
  const readableAccountsKey = $derived(readableAccounts.map((a) => a.connectionId).join(' '));
  $effect(() => {
    const key = readableAccountsKey;
    if (key)
      untrack(() => {
        for (const { provider, connectionId } of readableAccounts)
          void refreshUsage({ provider, model: '', connectionId });
      });
  });
  // An account's latest usage reading, whether a reading of it is under way or due, and whether
  // it can be read now (`ready`), without which its last reading is only what it was (`failed`).
  // An account this window is still finding out about (`awaiting`), on this computer until its
  // check answers or on another until the relay first reports it, is read once it can be, so its
  // last reading stands meanwhile, and its first one is due. Until one arrives, its bars wait in
  // the places its last reading here filled (`expected`). While a newer reading is under way or
  // due (`pending`), as for a reading kept from an earlier start, what the accounts used together
  // keeps what it showed.
  function usageReading(provider: ProviderId, connectionId: string) {
    const settings = { provider, model: '', connectionId };
    const key = usageKey(settings);
    const snapshot = snapshotFor(usageSnapshots, settings);
    const ready = canQueryConnection(connectionId, provider);
    const awaiting = !ready && awaitingAccount(connectionId);
    const loading = !!usageLoading[key] || ((ready || awaiting) && !snapshot && !usageErrors[key]);
    const failed = !!usageErrors[key] || (!ready && !awaiting);
    return {
      connectionId,
      snapshot,
      ready,
      awaiting,
      loading,
      failed,
      pending: !failed && (loading || awaiting || !!snapshot?.kept),
      expected: expectedLimits(provider, connectionId),
    };
  }
  // An account on this computer that its first check has not answered for yet.
  function awaitingCheck(connectionId: string | undefined) {
    const connection = workspace.fleet.connections.find((c) => c.id === connectionId);
    return (
      !!connection &&
      desktop() &&
      executionHost(workspace.fleet, connection.environmentId) === installation?.id &&
      !connectionStatuses[connection.id]
    );
  }
  // An account this window does not know yet whether it can read: one on this computer whose first
  // check has not answered, or one of another computer while the relay has not reported the
  // computers since this window loaded or paired, and is not failing.
  function awaitingAccount(connectionId: string | undefined) {
    if (awaitingCheck(connectionId)) return true;
    const connection = workspace.fleet.connections.find((c) => c.id === connectionId);
    return (
      !!connection &&
      !(
        desktop() && executionHost(workspace.fleet, connection.environmentId) === installation?.id
      ) &&
      !presenceHeard &&
      (paired || relayRestorePending) &&
      !syncError &&
      online
    );
  }
  // Whether an account's last reading stands as current, however old, until a newer one arrives:
  // one is under way or can be had, and the last one did not fail.
  function usageRenewing(settings: Pick<ChatSettings, 'provider' | 'model' | 'connectionId'>) {
    const key = usageKey(settings);
    return (
      !usageErrors[key] &&
      (!!usageLoading[key] ||
        canQueryConnection(settings.connectionId, settings.provider) ||
        awaitingAccount(settings.connectionId))
    );
  }
  // The kinds of limit an account's bars showed after a reading of all its limits, which they
  // wait in the next time it is listed before its first reading here.
  function rememberLimitsShown(provider: ProviderId, connectionId: string) {
    const snapshot = snapshotFor(usageSnapshots, { provider, model: '', connectionId });
    if (!snapshot || snapshot.partial) return;
    rememberShownLimits(
      provider,
      connectionId,
      visibleLimits(snapshot, { provider, model: '', reasoning: '', instructions: '' }).map(
        limitSlot,
      ),
      new Set(workspace.fleet.connections.map((c) => c.id)),
    );
  }
  // A listed account's 5-hour and weekly usage, as the bars below the composer show it: while
  // its first reading loads, and afterwards as last reported when it can no longer be read. An
  // account to sign in to says so instead.
  function listedUsage(id: string) {
    const option = agentOptions.find((option) => option.id === id);
    if (!option?.connectionId || option.attention) return undefined;
    const { snapshot, ready, awaiting, loading, failed, expected } = usageReading(
      option.provider,
      option.connectionId,
    );
    return snapshot || ready || awaiting
      ? { provider: option.provider, snapshot, loading, failed, expected }
      : undefined;
  }
  // The kinds of limit those bars show, each in its own column, so every account's bars sit in
  // one row and the accounts line up: those that any listed account shows.
  const listedColumns = $derived.by(() => {
    if (!agentPickerOpen) return [];
    const shown = new Set<LimitSlot>();
    for (const option of agentOptions) {
      const usage = listedUsage(option.id);
      if (!usage) continue;
      const settings: ChatSettings = {
        provider: usage.provider,
        model: '',
        reasoning: '',
        instructions: '',
      };
      for (const window of visibleLimits(
        usage.snapshot,
        settings,
        usage.loading && !usage.failed,
        usage.expected,
      ))
        shown.add(limitSlot(window));
    }
    return limitSlots.filter((slot) => shown.has(slot));
  });
  // Balancing (Settings → New chats, `src/lib/account-balance.ts`): a new chat starts on the
  // account of its agent, on its computer, that has used the least, until an account is chosen
  // for it. It is balanced between the accounts that can answer and were not left out there:
  // every one that can be chosen while their checks run, then those reported ready.
  const balanceCandidates = $derived.by(() => {
    if (!loaded || active || !draftBalanced || !workspace.preferences.balanceAccounts) return [];
    const excluded = excludedConnections(workspace.preferences, workspace.fleet);
    const choosable = locationConnections(
      workspace.fleet,
      selectedLocation,
      selectedSettings.provider,
    ).filter((c) => takesPart(c.id, excluded));
    const ready = choosable.filter((c) => connectionStatus(c.id)?.auth === 'ready');
    return ready.length && choosable.every((c) => connectionStatus(c.id)) ? ready : choosable;
  });
  // Whether balancing may start new chats on an account connection: one Settings did not leave
  // out, whose CLI there can answer for it.
  function takesPart(connectionId: string, excluded: Set<string>) {
    return (
      !excluded.has(connectionId) && canChooseConnection(connectionId) && !needsSignIn(connectionId)
    );
  }
  // Each of those accounts with its latest reading, and whether its check or first reading is
  // still under way.
  function balanceReadings() {
    const provider = selectedSettings.provider;
    return balanceCandidates.map((connection) => {
      const settings = { provider, model: '', connectionId: connection.id };
      const key = usageKey(settings);
      const snapshot = snapshotFor(usageSnapshots, settings);
      const readable = canQueryConnection(connection.id, provider);
      return {
        connection,
        settings,
        snapshot,
        readable,
        waiting:
          !connectionStatus(connection.id) ||
          (readable && (!!usageLoading[key] || (!snapshot && !usageErrors[key]))),
      };
    });
  }
  // Reads the usage of the accounts the open new chat is balanced between. Readings are kept for
  // a minute, so new chats opened one after another read them once.
  function refreshBalance() {
    for (const { readable, settings } of balanceReadings())
      if (readable) void refreshUsage(settings);
  }
  // New chats whose account was chosen with a reading of every account in hand. Such a choice
  // stays while no other account is better by more than the tolerance, and while a draft waits
  // under it.
  const balanceSettled = new Set<string>();
  // The new chat whose account was chosen from what was known as it opened, and the chat and
  // accounts whose readings were last asked for.
  let balanceChosen = '';
  let balanceRead = '';
  const draftFilled = $derived(prompt !== '' || attachedImages.length > 0);
  $effect(() => {
    if (!balanceCandidates.length) return;
    const id = scratchId;
    // Asked once as the chat opens, and again as its accounts' checks make them readable.
    const read = `${id} ${balanceReadings()
      .filter((reading) => reading.readable)
      .map((reading) => reading.connection.id)
      .join(' ')}`;
    untrack(() => {
      if (read === balanceRead) return;
      balanceRead = read;
      refreshBalance();
    });
    // Runs again as a check or a reading arrives, the draft empties or the picker closes.
    const readings = balanceReadings();
    const draft = { picking: agentPickerOpen, filled: draftFilled, mentions: hasComposerMentions };
    untrack(() => chooseBalanced(id, readings, draft));
  });
  function chooseBalanced(
    id: string,
    readings: ReturnType<typeof balanceReadings>,
    draft: { picking: boolean; filled: boolean; mentions: boolean },
  ) {
    const settled = balanceSettled.has(id);
    const current = selectedSettings.connectionId;
    // The picker's list stays as it is under the pointer. A settled choice moves only in an
    // empty draft; the first one also applies to a draft carried into the chat, short of
    // mentions chosen under its account.
    if (draft.picking || (settled ? draft.filled : draft.mentions)) return;
    const waiting = readings.some((reading) => reading.waiting);
    // Chosen already, or nothing is known of the accounts yet, as when the app starts: the
    // readings under way decide, all of them together.
    if (
      waiting &&
      (settled || balanceChosen === id || !readings.some((reading) => reading.snapshot)) &&
      readings.some((reading) => reading.connection.id === current)
    )
      return;
    const accounts = new Map(workspace.fleet.connections.map((c) => [c.id, c.accountId]));
    const activity = accountActivity(workspace.conversations, (connectionId) =>
      accounts.get(connectionId),
    );
    const choice = balancedAccount(
      readings.map(({ connection, snapshot }) => ({
        connectionId: connection.id,
        snapshot,
        running: activity.get(connection.accountId)?.running ?? 0,
        lastUsed: activity.get(connection.accountId)?.lastUsed ?? 0,
      })),
      { provider: selectedSettings.provider, model: selectedSettings.model },
      Date.now(),
      settled ? current : undefined,
    );
    if (waiting) balanceChosen = id;
    else balanceSettled.add(id);
    if (!choice || choice === current) return;
    // Like any change of settings, it ends a folder's late check of this chat's old ones.
    settingsRevision++;
    draftSettings = { ...draftSettings, connectionId: choice };
  }
  // The open new chat compares its accounts from the start, as on another computer.
  function balanceAfresh() {
    balanceSettled.delete(scratchId);
    if (balanceChosen === scratchId) balanceChosen = '';
  }
  // Whether the open new chat follows balancing, which its scratch chat keeps for its return.
  function followBalance(follows: boolean) {
    if (follows) balanceAfresh();
    draftBalanced = follows;
    const scratch = scratches.find((s) => s.id === scratchId);
    if (scratch) scratch.balanced = follows;
  }
  /** Settings → New chats: whether new chats start on the least used account of their agent. */
  async function setBalanceAccounts(enabled: boolean) {
    if (!loaded) throw new Error('The workspace is still loading.');
    const preferences = workspace.preferences;
    const before = preferences.balanceAccounts;
    const set = (value: boolean | undefined) => {
      if (value) preferences.balanceAccounts = true;
      else delete preferences.balanceAccounts;
    };
    set(enabled);
    try {
      await persistLocal();
    } catch {
      set(before);
      throw new Error('The setting could not be saved.');
    }
    // The new chat that is open follows it at once, unless something was written in it.
    if (!activeId && scratchId && (!enabled || !draftFilled)) followBalance(enabled);
  }
  // Where balancing chooses between accounts, for Settings, which leaves any of them out on each
  // computer: agent by agent, as the Agent picker lists them, then computer by computer, each
  // account marked when it needs signing in there and so cannot take part, with the usage of
  // those that take part, for what they used together.
  const balanceChoices = $derived.by(() => {
    const excluded = excludedConnections(workspace.preferences, workspace.fleet);
    const agents: BalanceAgent[] = [];
    for (const { provider, environmentId, connections } of balanceGroups(workspace.fleet)) {
      let agent = agents.find((a) => a.id === provider);
      if (!agent) {
        const { name, mark, color } = providers[provider];
        agents.push((agent = { id: provider, name, mark, color, computers: [] }));
      }
      const view = computers.find((c) => c.environments.some((e) => e.id === environmentId));
      agent.computers.push({
        id: environmentId,
        name: view?.name ?? 'Unknown computer',
        server: !!view?.wsl || serverEnvironment(environmentId),
        accounts: connections.map((c) => ({
          id: c.id,
          name: workspace.fleet.accounts.find((a) => a.id === c.accountId)?.name ?? '',
          color: accountColorValue(colorsByAccount.get(c.accountId)?.color),
          included: !excluded.has(c.id),
          signIn: needsSignIn(c.id),
        })),
        usage: connections.flatMap((c) =>
          takesPart(c.id, excluded) ? [usageReading(provider, c.id)] : [],
        ),
      });
    }
    return agents;
  });
  // What an agent's accounts on a computer used together, for Connections, as Settings shows it
  // for the accounts balancing chooses between there: those Settings did not leave out, where
  // the agent has several accounts. Connections reads them with its other accounts.
  function usedTogether(environmentIds: readonly string[], provider: ProviderId): PoolReading[] {
    const connections = workspace.fleet.connections.filter(
      (c) =>
        environmentIds.includes(c.environmentId) &&
        workspace.fleet.accounts.find((a) => a.id === c.accountId)?.provider === provider,
    );
    if (connections.length < 2) return [];
    const excluded = excludedConnections(workspace.preferences, workspace.fleet);
    return connections.flatMap((c) =>
      takesPart(c.id, excluded) ? [usageReading(provider, c.id)] : [],
    );
  }
  // While Settings shows them, the accounts balancing chooses between are read as Connections
  // reads its accounts: as it opens, every minute and on returning to the window.
  function balancedUsageTargets() {
    const excluded = excludedConnections(workspace.preferences, workspace.fleet);
    return balanceGroups(workspace.fleet).flatMap(({ provider, connections }) =>
      connections.flatMap((c) =>
        takesPart(c.id, excluded) && canQueryConnection(c.id, provider)
          ? [{ provider, model: '', connectionId: c.id }]
          : [],
      ),
    );
  }
  function refreshBalancedUsage() {
    if (workspace.preferences.balanceAccounts)
      for (const settings of balancedUsageTargets()) void refreshUsage(settings);
  }
  const balancedUsageKey = $derived(
    loaded && view === 'settings' && workspace.preferences.balanceAccounts
      ? balancedUsageTargets().map(usageKey).join('|')
      : '',
  );
  $effect(() => {
    if (balancedUsageKey) untrack(refreshBalancedUsage);
  });
  /** Settings → New chats: whether balancing may start new chats on an account on a computer. */
  async function setBalanceIncluded(connectionId: string, included: boolean) {
    if (!loaded) throw new Error('The workspace is still loading.');
    const preferences = workspace.preferences;
    const before = [preferences.balanceExcludedConnections, preferences.balanceExcluded] as const;
    // A connection that is gone leaves the list with the next change, which also replaces the
    // accounts earlier releases left out on every computer by their connections.
    const known = new Set(workspace.fleet.connections.map((c) => c.id));
    const excluded = [...excludedConnections(preferences, workspace.fleet)].filter(
      (id) => id !== connectionId && known.has(id),
    );
    if (!included) excluded.push(connectionId);
    const set = (connections?: string[], accounts?: string[]) => {
      if (connections?.length) preferences.balanceExcludedConnections = connections;
      else delete preferences.balanceExcludedConnections;
      if (accounts?.length) preferences.balanceExcluded = accounts;
      else delete preferences.balanceExcluded;
    };
    set(excluded);
    try {
      await persistLocal();
    } catch {
      set(...before);
      throw new Error('The setting could not be saved.');
    }
  }
  // A chat's account connection, whether another computer runs it, and its reported status.
  function replyConnection(settings: Pick<ChatSettings, 'provider' | 'connectionId'>) {
    const connection = workspace.fleet.connections.find((c) => c.id === settings.connectionId);
    const host = connection && executionHost(workspace.fleet, connection.environmentId);
    const remote = !!connection && host !== installation?.id;
    const status = settings.connectionId
      ? remote
        ? presence
            .find((p) => p.environmentId === host && p.online)
            ?.connections.find((c) => c.connectionId === settings.connectionId)
        : connectionStatuses[settings.connectionId]
      : statusFor(settings.provider);
    return { connection, remote, status };
  }
  const selectedReplyConnection = $derived(replyConnection(selectedSettings));
  const selectedConnection = $derived(selectedReplyConnection.connection);
  const selectedRemote = $derived(selectedReplyConnection.remote);
  const selectedStatus = $derived(selectedReplyConnection.status);
  // This computer could not check the selected account, which is then unverified, not missing.
  const selectedCheckFailed = $derived(
    !!selectedStatus && 'checkFailed' in selectedStatus && !!selectedStatus.checkFailed,
  );

  const selectedUsageKey = $derived(usageKey(selectedSettings));
  const selectedUsage = $derived(snapshotFor(usageSnapshots, selectedSettings));
  // Whether the selected account's first reading is under way or due, which its bars below the
  // composer wait for as Checking…; a reading then says which limits it has, and only those
  // show. One that failed leaves none waiting while it is tried again.
  const selectedUsageChecking = $derived.by(() => {
    if (usageErrors[selectedUsageKey] || (selectedUsage && !selectedUsage.partial)) return false;
    const { provider, connectionId } = selectedSettings;
    if (usageLoading[selectedUsageKey] || canQueryConnection(connectionId, provider)) return true;
    // An account here is read as soon as its check answers.
    return awaitingCheck(connectionId);
  });
  // Whether the selected account's last reading, which may be one this device kept from an
  // earlier start, stands as current until the newer one arrives.
  const selectedUsageRenewing = $derived(usageRenewing(selectedSettings));
  // How much of each usage limit every chat and reply used, estimated from the account readings
  // its replies saved and the readings this window holds (src/lib/limit-use.ts). It weighs every
  // reply, so it is worked out on a thread of its own (src/lib/limit-thread.ts) once the page is
  // idle after a save, a sync or a new reading, at most every five seconds, and only when a reply,
  // a reading or an account changed.
  let limitUse = $state.raw<LimitUseEstimate>(noLimitUse);
  const limitAccounts = $derived<LimitAccounts>({
    accounts: workspace.fleet.accounts.map(({ id, provider, name }) => ({ id, provider, name })),
    connections: workspace.fleet.connections.map(({ id, accountId }) => ({ id, accountId })),
  });
  const limitKeys = $derived(accountKeys(limitAccounts));
  const selectedLimitAccount = $derived(
    limitKeys(selectedSettings.connectionId, selectedSettings.provider).key,
  );
  const limitThread = createLimitThread((estimate) => (limitUse = estimate));
  const readReplies = createReplyReader();
  // The chats that changed since their replies were read for it, or every chat while none is named.
  let limitChats: Set<string> | undefined;
  let limitReading = Promise.resolve();
  const limitUseEvery = 5_000;
  let limitUseTimer: ReturnType<typeof setTimeout> | undefined;
  let limitUseLast = 0;
  // What the estimate was worked out from, which the cost report reads too.
  let limitUseRead = $state.raw<CostSource>();
  function estimateLimitUseSoon() {
    if (limitUseTimer !== undefined || !loaded) return;
    limitUseTimer = setTimeout(
      () => {
        const work = () => {
          limitUseTimer = undefined;
          limitUseLast = Date.now();
          updateLimitUse();
        };
        if (typeof requestIdleCallback === 'function')
          requestIdleCallback(work, { timeout: 2_000 });
        else work();
      },
      Math.max(0, limitUseLast + limitUseEvery - Date.now()),
    );
  }
  // One reading of the replies at a time.
  function updateLimitUse() {
    limitReading = limitReading.catch(() => {}).then(readLimitUse);
  }
  async function readLimitUse() {
    const session = workspaceSession;
    const changed = limitChats;
    limitChats = new Set();
    const reading = readReplies(liveField(workspace, 'conversations'), changed);
    const chats = await inSlices(reading, () => session === workspaceSession).catch((error) => {
      if (session === workspaceSession) limitChats = undefined;
      throw error;
    });
    if (!chats) return;
    const records = chats.flatMap((chat) => chat.records);
    const readings = Object.values(usageSnapshots);
    const keys = limitKeys;
    const same = (a: readonly unknown[], b: readonly unknown[]) =>
      a.length === b.length && a.every((item, n) => item === b[n]);
    const was = limitUseRead;
    if (was && was.keys === keys && same(was.records, records) && same(was.readings, readings))
      return;
    limitUseRead = { records, readings, keys };
    limitThread.update({
      chats,
      accounts: limitAccounts,
      // Plain copies, which is all a thread takes.
      live: readings.map((snapshot) => ({
        connectionId: snapshot.connectionId,
        provider: snapshot.provider,
        snapshot: { checkedAt: snapshot.checkedAt, windows: detached(snapshot.windows) },
      })),
      now: Date.now() / 1000,
    });
  }
  // The cost report opens on every reply saved until then. What it shows stays as the reader left
  // it, in this window's memory.
  let costsShown = $state(costChoices());
  $effect(() => {
    void workspaceSession;
    if (loaded && view === 'costs')
      untrack(() => {
        limitChats = undefined;
        updateLimitUse();
      });
  });
  const accountUsageTargets = $derived.by(() =>
    workspace.fleet.connections.flatMap((connection) => {
      const account = workspace.fleet.accounts.find((a) => a.id === connection.accountId);
      const host = executionHost(workspace.fleet, connection.environmentId);
      const status =
        host === installation?.id
          ? connectionStatuses[connection.id]
          : paired
            ? presence
                .find((p) => p.environmentId === host && p.online)
                ?.connections.find((c) => c.connectionId === connection.id)
            : undefined;
      return account && status?.installed && status.auth === 'ready'
        ? [{ provider: account.provider, model: '', connectionId: connection.id }]
        : [];
    }),
  );
  const accountUsageTargetKey = $derived(accountUsageTargets.map(usageKey).sort().join('|'));
  $effect(() => {
    const key = accountUsageTargetKey;
    if (loaded && view === 'connections' && key) untrack(() => void refreshAccountUsage());
  });
  const selectedConnectionAvailable = $derived(canQueryConnection(selectedSettings.connectionId));
  // The selected account is read when chosen and again once its check finds it ready, as at
  // startup, so its bars do not wait for the next minute's reading.
  $effect(() => {
    const provider = selectedSettings.provider;
    const model = selectedSettings.model;
    const connectionId = selectedSettings.connectionId;
    const available = selectedConnectionAvailable;
    if (loaded && view === 'chat' && available)
      untrack(() => void refreshUsage({ provider, model, connectionId }));
  });
  const selectedModelScope = $derived(modelScopeKey(selectedSettings));
  const selectedModelReady = $derived(!!active || !!selectedLocation);
  $effect(() => {
    const key = selectedModelScope;
    const ready = selectedModelReady;
    const available = selectedConnectionAvailable;
    if (loaded)
      untrack(() => {
        models = modelCache.get(key)?.catalog ?? structuredClone(fallbackModels);
        if (ready && available) void refreshModels(false);
        else {
          ++modelGeneration;
          modelsLoading = false;
          if (notice === modelRefreshWarning) notice = '';
        }
      });
  });
  const selectedAgent = $derived({
    ...selectedSettings,
    name: providers[selectedSettings.provider].name,
  });
  const availableModels = $derived(
    modelChoices(models, selectedSettings.provider, selectedSettings.model),
  );
  // Each choice's mark: its line's illustration and its version, so lines and versions differ
  // at a glance.
  const modelMarks = $derived(
    new Map(
      availableModels.map((model) => [
        model.id,
        modelMark(selectedSettings.provider, model.name.replace(/^CLI default\s*·\s*/, '')),
      ]),
    ),
  );
  const selectedModelMark = $derived(
    modelMark(selectedSettings.provider, selectedModelName(selectedSettings.model, availableModels)),
  );
  const currentModel = $derived(
    availableModels.find((model) => model.id === selectedSettings.model)!,
  );
  // The selected model's window, which sets what Claude reads of a rule it loads on demand.
  const contextWindow = $derived(currentModel?.contextWindow ?? undefined);
  // Red while a file is cut, which no dismissal hides; orange for a large file until dismissed.
  const contextBadge = $derived(
    instructionBadge(
      undismissed(
        instructionWarnings(
          instructionChecks[instructionKey]?.snapshot,
          instructionPlace(selectedSettings.connectionId, contextLocation),
          contextWindow,
        ),
      ),
    ),
  );
  const contextBadgeNote = $derived(
    contextBadge === 'danger'
      ? 'Instruction files cut'
      : contextBadge
        ? 'Large instruction files'
        : '',
  );
  // Fast mode belongs to the models that offer it; a chat keeps its choice while another model
  // is selected, as the CLIs do.
  const fastOffered = $derived(
    (selectedSettings.provider === 'claude' || selectedSettings.provider === 'codex') &&
      !!currentModel.fastMode,
  );
  // Codex's Persistent mode is the last stop of the Reasoning slider for a model that offers it, as
  // in the ChatGPT app (requested 2026-12-16), and a chat in it can always leave it. An orchestrator
  // takes no part: its workflow wakes it each time its turn has ended.
  const orchestrates = $derived(
    active
      ? !!workflows.missionOf(active.id)
      : currentScratch?.workflow?.mode === 'mission' && !currentScratch.workflow.id,
  );
  const persistent = $derived(persists(selectedSettings) && !orchestrates);
  const persistentOffered = $derived(
    selectedSettings.provider === 'codex' &&
      !orchestrates &&
      (persistent || !!currentModel.persistent),
  );
  const persistentStop = 'persistent';
  const reasoningLevels = $derived(
    reasoningScale(currentModel.reasoningLevels, selectedSettings.reasoning),
  );
  const reasoningOptions = $derived([
    ...reasoningLevels.map((id) => ({ id: id as string, name: reasoningName(id) })),
    ...(persistentOffered
      ? [
          {
            id: persistentStop,
            name: persistentName,
            title: currentModel.persistentDetail,
            apart: true,
          },
        ]
      : []),
  ]);
  const reasoningChosen = $derived(persistent ? persistentStop : selectedSettings.reasoning);
  // A level chosen is what new chats on the chat's model start with. Persistent is never
  // remembered: new chats start at the level chosen before it.
  function chooseReasoning(value: string) {
    if (value === persistentStop) {
      changeSettings({ ...selectedSettings, persistent: true });
      return;
    }
    changeSettings(
      {
        ...selectedSettings,
        reasoning: value as Reasoning,
        ...(persistent ? { persistent: false } : {}),
      },
      'reasoning',
    );
  }
  const recent = $derived(
    // A workflow's chats stay with their workflow, and a comparison is listed as one chat.
    listedChats(workspace.conversations, workspace.comparisons)
      .filter((c) => !workflowChats.has(c.id))
      .filter((c) =>
        `${c.title} ${providers[c.settings.provider].name} ${c.location?.path ?? ''} ${c.worktree?.folder ?? ''} ${computers.find((computer) => computer.id === (c.location ? locationComputerId(c.location) : ''))?.name ?? ''}`
          .toLowerCase()
          .includes(query.toLowerCase()),
      )
      .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)),
  );
  // Scratch chats with unsent content, newest first. Typing reads their titles only while searching.
  const sidebarScratches = $derived.by(() => {
    const search = query.toLowerCase();
    return scratches
      .filter(
        (s) =>
          s.filled &&
          !s.workflow &&
          (!search ||
            `${s.title} ${s.location?.path ?? ''} ${computers.find((computer) => computer.id === (s.location ? locationComputerId(s.location) : s.computerId))?.name ?? ''}`
              .toLowerCase()
              .includes(search)),
      )
      .sort((a, b) => b.createdAt - a.createdAt);
  });
  // History names session days, and a chat its days, from today, which moves on at midnight.
  let today = $state(startOfDay(Date.now()));
  // Chats pinned to the top of the tab they are in, Active or History.
  const pinsByChat = $derived(pinIndex(workspace.pins));
  // Where chats, folders and computers were moved by hand.
  const sidebarPlaces = $derived(orderIndex(workspace.sidebarOrder));
  // Chats agents started lie under the row of the chat they were started for, but for pinned ones,
  // which stand among the pins (src/lib/started-chats.ts). With nothing listed under rows
  // (Settings → Appearance), each has a row of its own.
  const recentIds = $derived(new Set(recent.map((c) => c.id)));
  const startedPlaces = $derived.by(() => {
    if (appearance.settings.subchats === 'off') return startedRows([], () => false);
    return startedRows(workspace.conversations, (id) => recentIds.has(id), {
      alone: (id) => pinsByChat.has(id) || hiddenChats.has(id),
      row: rowChat,
    });
  });
  /** The chat whose row stands for a chat: a comparison's first run for each of its runs. */
  const rowChat = (id: string) => {
    const compared = comparisonsByChat.get(id);
    return compared ? leadChat(compared) : id;
  };
  const noStarted: Conversation[] = [];
  /** The chats that lie under a row as started for its chat, the oldest first. */
  const startedUnder = (id: string): Conversation[] =>
    startedPlaces.under.get(id)?.flatMap((chat) => conversationsById.get(chat) ?? []) ?? noStarted;
  // Under a row show only the chats at work now (requested 2026-12-24: "it should only [show] the
  // currently running chats rather than everything"), those whose Monitors or chats of their own go
  // on among them, and the one on screen. The chat's Sub-chats list them all.
  const worksUnder = (c: Conversation) =>
    atWork(c) || monitored.chats.has(c.id) || chatShown(c);
  /** Whether a chat an agent started holds an answer to the user they have not seen. */
  const unreadUnder = (c: Conversation) =>
    !!finishedChats[c.id] &&
    !atWork(c) &&
    !atLimit(c, limitNow) &&
    !worksForStarter(c, toldReply(c.messages)?.id);
  /** The rows of those, besides one that needs the user or answered them unseen and those a search finds. */
  const startedShown = (started: Conversation[]) =>
    started.filter(
      (c) =>
        worksUnder(c) || unreadUnder(c) || waitsToGoOn(c) || (!!query && recentIds.has(c.id)),
    );
  /** Whether a chat's running reply waits for the user's answer. */
  const asksNow = (c: Conversation) => standing(c) === 'asking' || waitsToGoOn(c);
  const topChats = $derived(
    startedPlaces.hosts.size ? recent.filter((c) => !startedPlaces.hosts.has(c.id)) : recent,
  );
  /** The chats agents started for a chat and for those, the oldest first. */
  const startedOf = (id: string) =>
    startedFrom(id, starters(workspace.conversations)).flatMap(
      (chat) => conversationsById.get(chat) ?? [],
    );
  const iconsByFolder = $derived(folderIconIndex(workspace.folderIcons));
  // When each folder and computer was first used, by which those never moved by hand stand.
  const sidebarUses = $derived(
    firstUses(
      workspace.conversations.filter((c) => !hiddenChats.has(c.id)),
      sidebarScratches,
      workspace.fleet,
      installation,
      iconsByFolder,
    ),
  );
  const conversationGroups = $derived(
    groupConversations(
      topChats,
      workspace.fleet,
      installation,
      sidebarScratches,
      workspace.appSessions,
      today,
      pinsByChat,
      sidebarPlaces,
      sidebarUses,
    ),
  );
  // The icon of each folder the Folder picker lists, by its choice's id; read only while it is open.
  const folderChoiceIcons = $derived(
    new Map(
      [...savedLocations, ...(selectedFolder ? [selectedFolder] : [])].map((location) => [
        locationKey(location),
        folderIconOf(iconsByFolder, location)?.icon,
      ]),
    ),
  );
  // Chats snoozed until the app starts again. From the next start they wait at the top of the
  // Active tab until they are opened, snoozed again or closed.
  const snoozesByChat = $derived(snoozeIndex(workspace.snoozes));
  const lastStart = $derived(latestStart(workspace.appSessions));
  const snoozedChats = $derived.by(() => {
    const chats = new Map<string, Conversation>();
    if (snoozesByChat.size)
      for (const c of workspace.conversations) if (snoozesByChat.has(c.id)) chats.set(c.id, c);
    return chats;
  });
  const snoozeOf = (c: Conversation) => snoozeState(snoozesByChat.get(c.id), c, lastStart);
  // Chats the user moved to History or snoozed while they waited to go on after a usage limit
  // (src/lib/auto-continue.ts): from the limit's reset they wait atop the Active tab, beside the
  // snoozed ones, to be continued or dismissed, a chat still snoozed from the next start of the app.
  const heldChats = $derived.by(() => {
    const held: { chat: Conversation; at: number }[] = [];
    for (const c of workspace.conversations) {
      if (!c.archived || hiddenChats.has(c.id)) continue;
      const at = Date.parse(heldUntil(c) ?? '');
      if (Number.isFinite(at)) held.push({ chat: c, at });
    }
    return held;
  });
  const resetChats = $derived.by(() => {
    if (!heldChats.length) return [];
    // The shared clock ticks for this only while a held chat's limit has yet to reset.
    const now = heldChats.some((held) => held.at > Date.now()) ? clock.now : Date.now();
    return heldChats
      .filter((held) => held.at <= now && snoozeOf(held.chat) !== 'snoozed')
      .sort((a, b) => b.at - a.at)
      .map((held) => held.chat);
  });
  // A snoozed chat whose limit reset waits with those instead.
  const dueChats = $derived.by(() => {
    const due = dueSnoozes(workspace.snoozes, (id) => snoozedChats.get(id), lastStart).map(
      (due) => due.chat,
    );
    if (!resetChats.length) return due;
    const reset = new Set(resetChats.map((c) => c.id));
    return due.filter((c) => !reset.has(c.id));
  });
  // While searching, the Active tab lists the snoozed and reset chats the search matches.
  const searched = (chats: Conversation[]) => {
    if (!query || !chats.length) return chats;
    const matched = new Set(recent.map((c) => c.id));
    return chats.filter((c) => matched.has(c.id));
  };
  // Those of a project stand together, the projects as their folders do (requested 2026-12-26:
  // "group/sort the snoozed by their project").
  const ofProjects = (chats: Conversation[]) =>
    chats.length > 1
      ? byProject(chats, workspace.fleet, installation, sidebarPlaces, sidebarUses)
      : chats;
  const listedSnoozes = $derived(ofProjects(searched(dueChats)));
  const listedResets = $derived(ofProjects(searched(resetChats)));
  const heldChat = (id: string) => workspace.conversations.find((c) => c.id === id);
  // Whether a chat is the one on screen, also as the lead chat of the comparison on screen: its
  // row, and a card atop Active, show it as the open chat.
  const chatShown = (c: Conversation) =>
    view === 'chat' &&
    (activeId === c.id || (!!activeComparison && leadChat(activeComparison) === c.id));
  // The chats Monitors keep at work, which have not finished though their replies completed
  // (src/lib/monitored-chats.ts), and as their rows name them.
  const monitored = new MonitorWatch(
    () => hostBackground,
    () => awaitingStarted,
  );
  const monitoredList = $derived(
    monitoredRows(workspace.conversations, workspace.comparisons, monitored.chats),
  );
  // A chat they no longer keep at work finishes now, and one they begin to keep does not yet.
  $effect(() => {
    monitored.names;
    if (loaded)
      untrack(() => {
        noteFinishedChats();
        noteMonitoredChats();
      });
  });
  /** Whether a sync brings a reply another computer completed, in a chat as this device holds it. */
  function bringsCompletion(held: Conversation | undefined, incoming: Conversation) {
    const before = held?.messages.at(-1),
      after = incoming.messages.at(-1);
    return (
      after?.role === 'assistant' &&
      after.status === 'complete' &&
      (before?.id !== after.id || before.status !== after.status) &&
      // A chat this device has not met finishes here only when it is recent.
      (!!held || Date.now() - Date.parse(after.createdAt) < 86_400_000) &&
      !runsHere(after.settings?.connectionId ?? incoming.settings.connectionId)
    );
  }
  // When usage limits let go of the chats they hold back, where that is known (`limitedUntil`).
  const limitEnds = $derived(
    workspace.conversations.flatMap((c) => {
      const until = limitedUntil(c);
      return until && until !== Infinity ? [until] : [];
    }),
  );
  // The latest of those times that has passed, by which rows and the pending count tell the chats
  // still held back. The shared clock ticks for this only while one has yet to come.
  const limitNow = $derived.by(() => {
    const now = limitEnds.some((end) => end > Date.now()) ? clock.now : Date.now();
    return Math.max(0, ...limitEnds.filter((end) => end <= now));
  });
  // The app's icon counts the same (`setUnlistedChats`, `setMonitoredChats`), also as the workflows
  // that leave chats out load or change between saves, as Monitors begin and end, and as a limit
  // resets.
  const pendingChats = $derived(
    listedPendingCount(
      workspace.conversations,
      workspace.comparisons,
      workflows.chats,
      undefined,
      monitored.chats,
      limitNow,
    ),
  );
  $effect(() => {
    if (loaded) showPendingCount(pendingChats);
  });
  // Chats whose reply finished while the reader was elsewhere keep a dot in the sidebar until
  // they are opened. Reading state belongs to this window: never saved, exported or synced.
  let finishedChats = $state<FinishedChats>({});
  let observeFinishedChats = createFinishedChatTracker();
  function noteFinishedChats() {
    finishedChats = observeFinishedChats(
      workspace.conversations,
      finishedChats,
      view === 'chat' ? (activeId ?? undefined) : undefined,
      monitored.keeps,
    );
  }
  const namesSlant = $derived(slants(appearance.settings.rows));
  /** How a row looks that stands so since then: whether it is marked, and its classes. */
  function rowLook(stand: RowStand | undefined, since: number | undefined) {
    const marked = rowMarked(stand, since, appearance.settings.rows);
    return { marked, classes: rowClass(stand, marked) };
  }
  // The conversation on screen is read, including one whose reply ended while Connections,
  // Settings or a scratch chat was open.
  $effect(() => {
    const id = view === 'chat' ? activeId : null;
    if (id && untrack(() => finishedChats[id])) delete finishedChats[id];
  });
  // The newest, as a reply that takes over another runs beside it until that one ends.
  const observedReply = $derived(
    active?.messages.findLast((m) => m.role === 'assistant' && m.status === 'running'),
  );
  // It only waits for background work, so a message sent now goes at once.
  const waitingReply = $derived(
    active ? takeOverTarget(active, takeOverRefused, heardWaits) : undefined,
  );
  const activeRunning = $derived((!!activeId && !!runs[activeId]) || !!observedReply);
  const activeStopping = $derived(!!activeId && !!stopping[activeId]);
  const pendingSteer = $derived(
    observedReply?.runId ? steeringPending[observedReply.runId] : undefined,
  );
  const activeSteering = $derived(pendingSteer !== undefined);
  // A reply in Persistent mode goes on for hours or days: what is sent meanwhile reaches it, and
  // wakes it while it rests, rather than waiting for an end that may never come.
  const persistentReply = $derived(
    activeRunning && observedReply?.settings?.provider === 'codex' && persists(observedReply.settings),
  );
  // A reply this window started is running in any conversation.
  const localRunning = $derived(Object.keys(runs).length > 0);
  // Background work this computer still runs for each chat, including after its reply.
  let hostBackground = $state<Record<string, HostBackgroundWork>>({});
  // What the turns each chat's CLI here began by itself since its last reply did to the prompt
  // cache, which idle compaction counts from (src/lib/idle-compact.ts).
  let ownTurns = $state<Record<string, OwnTurns>>({});
  // Reservations of this computer for performance measurements (src/lib/pc-reservations.ts).
  let pcReservations = $state<PcReservation[]>([]);
  // Named reservations, such as a repository's landing turn, and builds waiting for a slot.
  let pcTurns = $state<PcTurn[]>([]);
  let pcSlots = $state<PcSlot[]>([]);
  // Chats waiting in pc_wait for a reservation of the computer to end, with what each asked to run.
  let pcWaiting = $state<string[]>([]);
  let pcWaits = $state<PcWait[]>([]);
  // Repositories' merge trains: the branches chats queued with pc_land.
  let pcTrains = $state<PcTrain[]>([]);
  // The memory builds and runs hold, and the builds running while others wait for room.
  let pcGrants = $state<PcGrant[]>([]);
  let pcBuilds = $state<PcBuilds>();
  // The builds and runs under way, and how many builds run at once here.
  let pcWorks = $state<PcTask[]>([]);
  // Those that show: one that ends as it starts never does. The same list while none is that young,
  // so that the rows reading it stay as they are from one second to the next.
  const pcTasks = $derived(
    pcWorks.every((task) => pcTaskShown(task, clock.now))
      ? pcWorks
      : pcWorks.filter((task) => pcTaskShown(task, clock.now)),
  );
  // Messages chats sent each other that their agents have not read yet: each travels from its
  // sender's row in the sidebar to its reader's, which shows an envelope until it is read
  // (src/lib/sidebar-motion.ts). `flownMessages` holds those whose envelope may show: landed, or
  // never flown.
  let pcMessages = $state<PcMessage[]>([]);
  const flownMessages = new SvelteSet<number>();
  const pcUnread = $derived(unreadByChat(pcMessages));
  const mailArriving = $derived(arrivingMail(pcMessages, flownMessages, Date.now()));
  // A chat's title, or a repository's merge train where its id stands for a chat's, or the
  // workflow, run or screen whose job waits at the gate or runs past it.
  const pcChatTitle = (id: string) =>
    pcName(id, (id) => {
      const job = pcJob(id);
      if (job?.kind === 'workflow') return workflows.summaries.get(job.owner)?.title || 'A workflow';
      if (job?.kind === 'screen')
        return (
          Object.values(screenShelves)
            .flatMap((shelf) => shelf.screens)
            .find((screen) => screen.id === job.owner)?.title || 'A screen'
        );
      return workspace.conversations.find((c) => c.id === id)?.title || 'Another chat';
    });
  // Where each chat stands with this computer, which its sidebar row and its running reply show.
  const pcNow = $derived({
    reservations: pcReservations,
    turns: pcTurns,
    slots: pcSlots,
    waiting: pcWaiting,
    waits: pcWaits,
    trains: pcTrains,
    grants: pcGrants,
    builds: pcBuilds,
    works: pcTasks,
  });
  // What the open chat waits for on this computer, a card in its running reply, and what it has
  // under way here once a wait ended, a card of its own.
  const activeHold = $derived(active ? pcHold(pcNow, active.id, pcChatTitle) : undefined);
  const activeWork = $derived(active ? pcActive(pcNow, active.id) : undefined);
  // The chats those cards name, which open from them.
  const holdChats = $derived(
    active
      ? {
          self: active.id,
          title: pcChatTitle,
          opens: (id: string) => workspace.conversations.some((c) => c.id === id),
          open: (id: string) => {
            const conversation = workspace.conversations.find((c) => c.id === id);
            if (conversation) openConversation(conversation);
          },
          openReservations: () => (reservationsOpen = true),
        }
      : undefined,
  );
  const pcShown = $derived(
    pcBusy({ reservations: pcReservations, turns: pcTurns, slots: pcSlots, trains: pcTrains }),
  );
  const pcTitle = $derived(
    [
      pcReservationTitle(pcReservations, pcChatTitle),
      pcQueueTitle({ turns: pcTurns, slots: pcSlots, trains: pcTrains, works: pcTasks }),
    ]
      .filter(Boolean)
      .join(' · ') || 'Reservations',
  );
  // Chats whose background work reported while the window read their replies' work back from
  // their files: what it reports is recorded in order, once that work is here.
  const backgroundReads = new Map<string, Promise<void>>();
  function applyBackgroundWork(event: BackgroundWorkEvent) {
    if (event.kind === 'snapshot') {
      const heard = heardBackgroundWork(event);
      if (heard) hostBackground[event.conversationId] = heard;
      else delete hostBackground[event.conversationId];
      const own = heardOwnTurns(event);
      if (own) ownTurns[event.conversationId] = own;
      else delete ownTurns[event.conversationId];
      if (!event.runs.length) settleWork();
      return;
    }
    // An outcome belongs in the record of a reply that ended, which a chat held light left to
    // its file: recorded in a message without it, the call it updates would pass for a new one.
    const id = event.conversationId;
    const waiting = backgroundReads.get(id);
    const held = waiting ? undefined : workspace.conversations.find((c) => c.id === id);
    const light = storeKeepsWork() && !!held && untrack(() => keptWork.keeps(held));
    // This computer's app records it in that reply itself, whose work a chat shown reads.
    if (appRecordsReplies() && (waiting || light)) return;
    if (waiting || light) {
      const next = (waiting ?? Promise.resolve())
        .then(() => wholeChat(id))
        .then(() => recordBackgroundWork(event))
        .finally(() => {
          if (backgroundReads.get(id) === next) backgroundReads.delete(id);
        });
      backgroundReads.set(id, next);
      return;
    }
    recordBackgroundWork(event);
  }
  function recordBackgroundWork(event: Exclude<BackgroundWorkEvent, { kind: 'snapshot' }>) {
    // A task that finished after its reply ended records its outcome in that reply, as do the
    // sub-agents and workflows of a reply that handed its process to the next message.
    const reply = workspace.conversations
      .find((c) => c.id === event.conversationId)
      ?.messages.find((m) => m.role === 'assistant' && m.runId === event.runId);
    if (!reply) return;
    const clock =
      event.kind === 'workflow'
        ? applyRunEvent(reply, { kind: 'nativeworkflow', nativeWorkflows: event.nativeWorkflows })
        : applyRunEvent(reply, { kind: 'tool', tool: event.tool });
    // This computer's app saves what it records, and this window shows it.
    if (appRecordsReplies()) {
      localChanges++;
      marks.recorded(event.conversationId, reply.id, !!clock);
      return;
    }
    // Outcomes are saved at once; sub-agents' progress goes out with the next sync and save, and
    // a task's running time without hurry.
    if (clock) {
      localChanges++;
      marks.quiet(event.conversationId, reply.id);
    } else if (
      (event.kind === 'tool' && !event.tool.parentId && event.tool.status !== 'running') ||
      streamSaveDue()
    ) {
      saveSoon(event.conversationId, reply.id);
    } else {
      localChanges++;
      marks.chat(event.conversationId, reply.id);
    }
  }
  // A chat whose reply ended stays active while its monitors run, until each reports its
  // outcome or its process is released, and while its agent acts on what one reported. A
  // comparison's row tells of every run's. Another computer says only that some keep a chat going.
  function rowMonitors(c: Conversation): { running: number; acting: boolean } {
    const compared = comparisonsByChat.get(c.id);
    let running = 0,
      acting = false;
    for (const id of compared ? compared.runs.map((run) => run.conversationId) : [c.id]) {
      const work = hostBackground[id];
      // One that awaits chats its agent started, whose rows show them, has no monitor of its own.
      if (!work) running += Number(monitored.elsewhere.has(id) && !workingFor.has(id));
      else running += work.runs.filter((run) => run.kind === 'monitor').length;
      acting ||= !!work?.monitored;
    }
    return { running, acting: acting && !running };
  }
  // What a sidebar row adds to its chat's title, on hover and for assistive technology.
  function rowNotes(
    finished: boolean,
    monitors?: { running: number; acting: boolean },
    plan?: { count: number; complete: number; total: number },
    snoozed = false,
  ): string[] {
    const running = monitors?.running ?? 0;
    return [
      ...(plan ? [planCountText(plan, 'plan step')] : []),
      ...(finished ? ['New reply'] : []),
      ...(running === 1 ? ['Monitor still running'] : []),
      ...(running > 1 ? [`${running} monitors still running`] : []),
      ...(monitors?.acting ? ['Acting on its monitor'] : []),
      ...(snoozed ? ['Snoozed'] : []),
    ];
  }
  const switchNotices = $derived(
    replySwitches(active?.messages ?? [], (id) => accountName(workspace.fleet, id)),
  );
  const accountSwitches = $derived(replyAccountSwitches(active?.messages ?? []));
  // Other accounts of this chat's agent on its computer that may take the next reply.
  // Claude and Codex conversations start a fresh native session for the new account.
  const switchableConnections = $derived(
    active && (selectedSettings.provider === 'claude' || selectedSettings.provider === 'codex')
      ? scopedConnections.filter(
          (c) =>
            c.id !== selectedSettings.connectionId &&
            workspace.fleet.accounts.find((a) => a.id === c.accountId)?.provider ===
              selectedSettings.provider &&
            canChooseConnection(c.id),
        )
      : [],
  );
  const lastReplyConnection = $derived(
    active?.messages.findLast((m) => m.role === 'assistant' && !!m.settings?.connectionId)
      ?.settings?.connectionId,
  );
  // Another account takes the next message, also when chosen while a reply runs: that reply
  // finishes on its own account.
  const accountSwitchPending = $derived(
    !!active &&
      !!lastReplyConnection &&
      !!selectedSettings.connectionId &&
      lastReplyConnection !== selectedSettings.connectionId,
  );
  const timeTotals = $derived(replyTimeTotals(active?.messages ?? []));
  // Codex reports its threads' running totals: each reply's own tokens count from the usage of
  // the reply before it that reported them (src/lib/spend.ts).
  const earlierUsages = $derived(
    active?.settings.provider === 'codex' ? earlierUsage(active.messages) : undefined,
  );
  // What each Claude reply cost by itself, where it saved more (src/lib/claude-costs.ts).
  const replyCosts = $derived(
    active?.settings.provider === 'claude' ? claudeCosts(active.messages) : undefined,
  );
  // A chat from another day, or continued on one, shows where each of its days begins.
  const dayStarts = $derived(chatDays(active?.messages ?? [], today));
  const chatChanges = $derived(
    separateMemory(
      summarizeFileChanges((active?.messages ?? []).filter((m) => !allUndone(m)).map(keptEdits)),
    ),
  );
  // The model and reasoning the next message changes from the running reply's; another account
  // is named apart (`accountSwitchPending`).
  const nextReplyChanged = $derived(
    !!observedReply?.settings &&
      replySettingsChanged(observedReply.settings, {
        ...selectedSettings,
        connectionId: observedReply.settings.connectionId,
      }),
  );
  // A chat a workflow run started is the workflow's to drive: it is read here, never written in.
  const readOnlyChat = $derived(!!active && workflows.readOnly(active.id));
  const canSend = $derived(
    loaded &&
      !readOnlyChat &&
      !startingHere &&
      !historyBusy &&
      !historyAction &&
      !imagesLoading &&
      !imagesSending &&
      (!attachedImages.length || imagesSupported) &&
      !selectingLocation &&
      !locationPending &&
      (!selectedLocation ||
        selectedSettings.connectionId ||
        executionHost(workspace.fleet, selectedLocation.environmentId) === installation?.id) &&
      (!!selectedLocation || !!active) &&
      (!selectedLocation ||
        (!!active && !selectedLocation.path) ||
        scopedConnections.some((c) => c.id === selectedSettings.connectionId)) &&
      !activeRunning &&
      (desktop() || paired) &&
      (desktop() || online) &&
      (!selectedRemote || (paired && !syncError)) &&
      !!selectedStatus?.installed &&
      selectedStatus.auth === 'ready',
  );
  const activeQueue = $derived(activeId ? (queued[activeId] ?? []) : []);
  // The open Codex chat's goal, as its latest reply that reported one left it.
  const activeGoal = $derived(active?.settings.provider === 'codex' ? chatGoal(active) : undefined);
  // The open chat's queued messages that still go by themselves, which a rewind or Undo waits for.
  const activeWaiting = $derived(activeQueue.filter((m) => !m.held));
  const canCompact = $derived(canSend && !active?.rewind && !!active?.messages.some(m => m.role === 'assistant') &&
    ['claude', 'codex'].includes(selectedSettings.provider) &&
    active?.messages.findLast(m => m.role === 'assistant')?.settings?.connectionId === selectedSettings.connectionId);
  // A Gemini reply steers by a prompt of its own, which its running turn takes (gemini_acp.rs).
  const steeringSupported = $derived(
    observedReply?.settings?.provider === 'codex' ||
      observedReply?.settings?.provider === 'claude' ||
      observedReply?.settings?.provider === 'gemini',
  );
  // Codex takes images, skills and mentions into a turn under way; the other agents only text.
  const steerCarries = $derived(observedReply?.settings?.provider === 'codex');
  const steerReady = $derived(
    loaded &&
      !readOnlyChat &&
      activeRunning &&
      steeringSupported &&
      !observedReply?.compact &&
      !!observedReply?.runId &&
      !activeStopping &&
      !activeSteering &&
      !imagesLoading &&
      !imagesSending &&
      (desktop() || (paired && online)) &&
      (!selectedRemote || (paired && !syncError)),
  );
  // What the reply cannot take while it runs, such as what was chosen for another account, which
  // answers the next message.
  const steerHeld = $derived(
    prompt.trimStart().startsWith('/') ||
      (hasComposerMentions && (!steerCarries || accountSwitchPending)) ||
      (!steerCarries && !!attachedImages.length),
  );
  const canSteer = $derived(
    steerReady && !steerHeld && (!!prompt.trim() || !!attachedImages.length),
  );
  // A message may wait for the running reply of the open conversation.
  const canQueue = $derived(
    loaded &&
      !!active &&
      activeRunning &&
      !activeSteering &&
      !activeStopping &&
      !imagesLoading &&
      !imagesSending &&
      (!attachedImages.length || imagesSupported) &&
      !selectingLocation &&
      !locationPending &&
      (desktop() || paired) &&
      (desktop() || online),
  );
  // While a reply runs, the send button stops it whenever the composer holds nothing to send
  // (requested 2026-12-07): nothing is written, or what is written is already on its way to the
  // reply as a steer. Images being read or kept are something to send.
  const sendStops = $derived(
    activeRunning &&
      (activeStopping ||
        (!attachedImages.length &&
          !imagesLoading &&
          !imagesSending &&
          (!prompt.trim() || prompt.trim() === pendingSteer))),
  );
  // Sending a message turns the arrow into Stop under the same pointer, so Stop answers only after
  // it has shown for as long as a double click lasts: its second half never stops the reply.
  let stopReady = $state(false);
  $effect(() => {
    if (!sendStops) return;
    const timer = setTimeout(() => (stopReady = true), 500);
    return () => {
      clearTimeout(timer);
      stopReady = false;
    };
  });
  // A stopped reply hands a queued message back to the composer, which turns Stop into the arrow:
  // the second half of a double click on Stop does not send it.
  const sendOnce = (event: MouseEvent) => {
    if (event.detail > 1) event.preventDefault();
  };
  // The computers that answer for screens: every host, named by its own environment.
  const screenHosts = $derived.by(() => {
    const fleet = workspace.fleet;
    return [...new Set(fleet.environments.map((e) => executionHost(fleet, e.id)))].filter((host) =>
      fleet.environments.some((e) => e.id === host),
    );
  });
  const screenSummary = (id: string) => {
    for (const shelf of Object.values(screenShelves)) {
      const screen = shelf.screens.find((s) => s.id === id);
      if (screen) return screen;
    }
  };
  const openedScreenSummary = $derived(openedScreen ? screenSummary(openedScreen.id) : undefined);
  const screenCount = $derived(
    Object.values(screenShelves).reduce((count, shelf) => count + shelf.screens.length, 0),
  );
  // The Screens tab lists each computer's screens in the groups it files them in (requested
  // 2026-11-24), each group's own groups by name and its screens newest first, filtered by the
  // search (src/lib/screen-groups.ts).
  const shelvedGroups = $derived(
    Object.values(screenShelves).flatMap((shelf) => shelf.groups ?? []),
  );
  const shelvedScreens = $derived(Object.values(screenShelves).flatMap((shelf) => shelf.screens));
  const screenSections = $derived.by((): ScreenTreeSection[] => {
    const fleet = workspace.fleet;
    const computerOf = (environmentId: string) => {
      const environment = fleet.environments.find((e) => e.id === environmentId);
      if (!environment) return;
      const id = computerViewId(environment);
      return { id, name: computers.find((c) => c.id === id)?.name ?? environment.name };
    };
    return screenTree(shelvedGroups, shelvedScreens, computerOf, query).map((section) => {
      // A new group at a computer's top holds the screens of that computer's own environment.
      const environment = fleet.environments.find(
        (e) => computerViewId(e) === section.id && screenHost(e.id),
      );
      const host = environment && screenHost(environment.id);
      return {
        ...section,
        environmentId: environment?.id,
        groupable: !!host && !!screenShelves[host]?.groups,
        online: computerOnline(section.id),
      };
    });
  });
  const screenProblems = $derived(
    Object.entries(screenShelves)
      .filter(([, shelf]) => shelf.error)
      .map(([host, shelf]) => ({
        host,
        name:
          computers.find((c) => c.environments.some((e) => e.id === host))?.name ?? 'A computer',
        error: shelf.error!,
      })),
  );
  const screensLoading = $derived(Object.values(screenShelves).some((shelf) => shelf.loading));
  // A count shows once a computer answered, so an unread list never reads as none.
  const screensChecked = $derived(Object.values(screenShelves).some((shelf) => shelf.checkedAt));
  // A workflow's chat is named by its workflow, static or dynamic.
  const viewTitle = $derived.by(
    () =>
      ({
        chat:
          (workflowChatShown && readOnlyChat ? active?.title : undefined) ??
          (chatWorkflow ? workflows.summaries.get(chatWorkflow)?.title : undefined) ??
          active?.title ??
          (currentScratch?.workflow && !currentScratch.workflow.id
            ? currentScratch.workflow.mode === 'mission'
              ? 'New dynamic workflow'
              : 'New workflow'
            : currentScratch?.workflow?.id
              ? 'Workflow'
              : 'New conversation'),
        connections: 'Connections',
        settings: 'Settings',
        costs: 'Cost report',
        screen: openedScreenSummary?.title ?? 'Screen',
        workflow: (openedWorkflow && workflows.summaries.get(openedWorkflow)?.title) || 'Workflow',
      })[view],
  );
  /** Reads the screens of each reachable host again, unless it answered moments ago. */
  function refreshScreens(hosts: string[] = screenHosts, force = false) {
    const session = workspaceSession;
    for (const host of hosts) {
      if (!environmentOnline(host)) continue;
      const shelf = (screenShelves[host] ??= { screens: [], loading: false });
      if (shelf.loading || (!force && shelf.checkedAt && Date.now() - shelf.checkedAt < 15_000))
        continue;
      shelf.loading = true;
      const turn = regroupTurns[host] ?? 0;
      void listScreens(host).then(
        ({ screens, groups }) => {
          if (session !== workspaceSession) return;
          // A change to its groups sent meanwhile answers with them as they are then, so the
          // groups this list read may already be old.
          const before = (regroupTurns[host] ?? 0) !== turn ? screenShelves[host] : undefined;
          screenShelves[host] = {
            screens: before ? keptGroups(screens, before.screens) : screens,
            groups: before ? before.groups : groups,
            loading: false,
            checkedAt: Date.now(),
          };
        },
        (e) => {
          if (session !== workspaceSession) return;
          // The list it gave before stays, as last reported.
          screenShelves[host] = {
            screens: screenShelves[host]?.screens ?? [],
            groups: screenShelves[host]?.groups,
            loading: false,
            checkedAt: Date.now(),
            error: (e instanceof Error ? e.message : String(e)).replace(/^Error: /, ''),
          };
        },
      );
    }
  }
  // Each change to a computer's groups, counted so only the newest one's answer shows.
  const regroupTurns: Record<string, number> = {};
  /**
   * Changes how a computer's screens are grouped (src/lib/screen-groups.ts). A move or a rename
   * shows at once; the computer's answer then shows the groups as it keeps them, unless a later
   * change was sent meanwhile, and a refused change reads the computer's list again.
   */
  async function regroupOnHost(environmentId: string, request: RegroupRequest) {
    const host = screenHost(environmentId);
    if (!host) throw new Error('This screen’s computer is no longer in Connections.');
    const session = workspaceSession;
    const turn = (regroupTurns[host] = (regroupTurns[host] ?? 0) + 1);
    const shelf = screenShelves[host];
    const before = shelf && { screens: shelf.screens, groups: shelf.groups };
    const shown = shelf ? regroupLocally(shelf, request) : undefined;
    if (shelf && shown) {
      shelf.screens = shown.screens;
      shelf.groups = shown.groups;
    }
    try {
      const answer = await regroupScreens(environmentId, request);
      const now = screenShelves[host];
      if (session === workspaceSession && now && regroupTurns[host] === turn) {
        now.groups = answer.groups;
        now.screens = regrouped(now.screens, answer);
      }
      return answer;
    } catch (e) {
      if (session === workspaceSession) {
        const now = screenShelves[host];
        if (now && before && shown && regroupTurns[host] === turn) {
          now.screens = before.screens;
          now.groups = before.groups;
        }
        refreshScreens([host], true);
      }
      throw e;
    }
  }
  $effect(() => {
    if (loaded && conversationScope === 'screens') untrack(() => refreshScreens());
  });
  // This computer's own screens are counted from the start; others' when the tab opens.
  $effect(() => {
    if (loaded && desktop())
      untrack(() => refreshScreens(screenHosts.filter((host) => host === installation?.id)));
  });
  /** The host that keeps the screens of an environment. */
  const screenHost = (environmentId: string) =>
    workspace.fleet.environments.some((e) => e.id === environmentId)
      ? executionHost(workspace.fleet, environmentId)
      : undefined;
  /** A reply saved a screen, so its computer's list changed. */
  function screenSaved(environmentId: string) {
    const host = screenHost(environmentId);
    if (host) refreshScreens([host], true);
  }
  /**
   * Opens a claude.ai artifact in the browser where the window shows none, as Claude Code's
   * terminal opens it: once per artifact in this window, since each time is another tab, while its
   * chat is on screen in the focused desktop window. Its card opens it any time.
   */
  function openInBrowser(chat: string, artifact: PublishedArtifact) {
    if (
      !desktop() ||
      panelChat !== chat ||
      document.visibilityState !== 'visible' ||
      !windowFocused()
    )
      return;
    const key = 'agent-studio.opened-artifacts';
    let opened: unknown;
    try {
      opened = JSON.parse(sessionStorage.getItem(key) ?? '[]');
    } catch {
      opened = [];
    }
    const ids = Array.isArray(opened) ? opened.filter((id) => typeof id === 'string') : [];
    if (ids.includes(artifact.id)) return;
    sessionStorage.setItem(key, JSON.stringify([...ids, artifact.id]));
    void openLink(artifact.url).catch(() => {});
  }
  /** What a screen's computer last reported of it, kept in its list. */
  function noteScreen(detail: ScreenDetail) {
    const host = screenHost(detail.environmentId);
    if (!host) return;
    const {
      html: _html,
      actions: _actions,
      mcpTools: _tools,
      account: _account,
      digest: _digest,
      ...summary
    } = detail;
    const shelf = (screenShelves[host] ??= { screens: [], loading: false });
    const index = shelf.screens.findIndex((s) => s.id === detail.id);
    if (index >= 0) shelf.screens[index] = summary;
    else shelf.screens.unshift(summary);
  }
  function openScreen(environmentId: string, id: string) {
    openedScreen = { environmentId, id };
    const key = `${workspaceSession}/${environmentId}/${id}`;
    if (!keptScreens.some((kept) => kept.key === key)) keptScreens.push({ key, environmentId, id });
    view = 'screen';
    sidebarOpen = false;
    const host = screenHost(environmentId);
    if (host && !screenSummary(id)) refreshScreens([host]);
  }
  function screenDeleted() {
    if (!openedScreen) return;
    const host = screenHost(openedScreen.environmentId);
    const shelf = host ? screenShelves[host] : undefined;
    const id = openedScreen.id;
    if (shelf) shelf.screens = shelf.screens.filter((s) => s.id !== id);
    keptScreens = keptScreens.filter((kept) => kept.id !== id);
    openedScreen = undefined;
    view = 'chat';
  }
  /** The shell a screen's page runs commands in unless they name one: bash outside Windows. */
  function screenShell(environmentId: string): 'powershell' | 'bash' {
    const environment = workspace.fleet.environments.find((e) => e.id === environmentId);
    return !environment || (environment.platform === 'windows' && !environment.distribution)
      ? 'powershell'
      : 'bash';
  }
  /**
   * `studio.chat`: a new conversation in the screen's folder, with the text as its draft, sent
   * at once when the page asks.
   */
  function chatFromScreen(text: string, screen: ScreenDetail, sending = false) {
    const environment = workspace.fleet.environments.find((e) => e.id === screen.environmentId);
    if (!environment) {
      notice = 'This screen’s computer is no longer in Connections.';
      return;
    }
    newChat(undefined, undefined, {
      computerId: environment.computerId,
      environmentId: environment.id,
      path: screen.project,
    });
    prompt = text;
    keepDraft(composerContent());
    void tick().then(() => {
      composerInput?.focus();
      if (sending) void send();
    });
  }

  // ---- Workflows -----------------------------------------------------------
  const activeWorkflow = $derived(active ? workflows.runOf(active.id) : undefined);
  // The chats each run in progress started are listed under the row it works for (requested
  // 2026-12-20: "Show subchats on the left sidemenu like it's a subitem of the chat, also count
  // background/"hidden" workflows"; src/lib/subchats.ts): in the Agent mode under the chat of
  // yours whose agent started it, else under its own row, and in the Workflow mode under its
  // workflow's.
  const conversationsById = $derived(new Map(workspace.conversations.map((c) => [c.id, c])));
  const noAgents: WorkingSubagent[] = [];
  // Chats at work now for the chat whose agent started them, by that chat.
  const workingFor = $derived.by(() => {
    const ids = new Set<string>();
    for (const c of workspace.conversations)
      if (c.startedBy && !c.startedBy.apart && conversationRunning(c) && chatCalls.reports(c))
        ids.add(c.startedBy.chatId);
    return ids;
  });
  /**
   * Whether a chat whose reply ended goes on by itself once a chat its agent started has ended
   * (src/lib/chat-calls.ts): one this computer runs, in use, whose last reply completed and
   * whose account can answer now. A chat of a workflow's run is the workflow's to send on, and one
   * the user stopped, put away or rewound, or that a stop cut off, waits for them.
   */
  function mayWake(c: Conversation) {
    const last = c.messages.at(-1);
    return (
      desktop() &&
      !c.archived &&
      !c.rewind &&
      last?.role === 'assistant' &&
      last.status === 'complete' &&
      !last.cutOff &&
      !neverWoken(c.id) &&
      chatHost(c) === installation?.id &&
      readyToSend(c) &&
      !exhaustedUntil(
        snapshotFor(usageSnapshots, { ...c.settings, model: '' }),
        c.settings,
        Date.now(),
      )
    );
  }
  // The chats the open chat's agent started, by the run of the reply that did, which shows them while
  // it runs, and the chat whose agent started the open one.
  const startedCards = $derived.by(() => {
    const cards = new Map<string, StartedCard[]>();
    const started = active
      ? workspace.conversations.filter((c) => c.startedBy?.chatId === activeId)
      : [];
    for (const c of started.sort((a, b) => a.createdAt.localeCompare(b.createdAt))) {
      const reply = c.messages.findLast((m) => m.role === 'assistant' && !m.idleCompact);
      const now = standing(c);
      const card: StartedCard = {
        id: c.id,
        title: c.title,
        standing: now,
        since: Date.parse(reply?.createdAt ?? ''),
        ...(now === 'limited' && reply ? { wait: limitWait(reply, c.settings.provider) } : {}),
        ...rowUses(c, reply?.status === 'running' ? reply : undefined),
        open: () => openConversation(c),
      };
      const run = c.startedBy?.runId ?? '';
      cards.set(run, [...(cards.get(run) ?? []), card]);
    }
    return cards;
  });
  const activeStarter = $derived(conversationsById.get(active?.startedBy?.chatId ?? ''));
  // Everything the open chat's agent started, at work or ended (requested 2026-12-24: "a way to see
  // the history of all related workflows, chats and sub-agents"; src/lib/related.ts), which the
  // toolbar's Sub-chats list and open. They are gathered only while that list is open.
  let relatedOpen = $state(false);
  $effect(() => {
    activeId;
    untrack(() => (relatedOpen = false));
  });
  const startedAny = $derived(
    !!activeId &&
      (workspace.conversations.some((c) => c.startedBy?.chatId === activeId) ||
        [...workflows.summaries.values()].some(
          (s) => s.kind === 'run' && workflows.caller(s) === activeId,
        )),
  );
  const relatedShown = $derived(startedAny || !!active?.messages.some(ranAgents));
  const related = $derived(
    active && relatedOpen
      ? relatedTo({
          chat: active,
          chats: workspace.conversations,
          runs: workflows.summaries.values(),
          caller: (run) => workflows.caller(run),
        })
      : [],
  );
  const relatedByKey = $derived(new Map(related.map((one) => [one.key, one])));
  const relatedOptions = $derived.by(() => {
    const now = relatedGoesOn(related) ? clock.now : Date.now();
    return related.map((one) => ({
      id: one.key,
      name: one.name,
      group: one.group,
      detail: relatedDetail(one, now),
      attention: one.state === 'asking',
    }));
  });
  /** The sub-agent shown beside the open chat, which its Sub-chats mark. */
  const relatedChosen = $derived.by(() => {
    const view = activeId ? subagentViews[activeId] : undefined;
    return view ? `agent:${view.messageId}:${view.agentId}` : '';
  });
  function openRelated(key: string) {
    const one = relatedByKey.get(key);
    if (one?.kind === 'agent') openSubagent(one.message, one.agent);
    else if (one?.kind === 'run') openWorkflow(one.run);
    else if (one) {
      const chat = conversationsById.get(one.chat);
      if (chat && workflowChats.has(chat.id)) openWorkflowChat(chat.id);
      else if (chat) openConversation(chat);
    }
  }
  const neverWoken = (id: string) => workflows.readOnly(id) || !!workflows.missionOf(id);
  // Chats that have not finished though their own reply ended: chats their agent started, or asked for
  // something, still work for them, or ended a moment ago.
  const awaitingStarted = $derived.by(() => {
    const waiting = new Set<string>();
    for (const c of workspace.conversations) {
      const by = c.startedBy;
      if (!by || by.apart || waiting.has(by.chatId) || !chatCalls.reports(c)) continue;
      const starter = conversationsById.get(by.chatId);
      if (starter && mayWake(starter)) waiting.add(starter.id);
    }
    // So do chats their agents asked for something. One its user stopped brings nobody back.
    for (const [id, others] of Object.entries(askedChats)) {
      const answers = others.some((other) => {
        const chat = conversationsById.get(other);
        return !!chat && !['idle', 'cancelled'].includes(standing(chat));
      });
      const asker = answers && !waiting.has(id) ? conversationsById.get(id) : undefined;
      if (asker && mayWake(asker)) waiting.add(id);
    }
    return waiting;
  });
  const subchatPlaces = $derived.by(() => {
    const runs: PlacedRun[] = [];
    // The Workflow mode's rows, saved workflows and dynamic workflows of their own, as the
    // search leaves them all, by the chat each row opens.
    const rows = new Map<string, string | undefined>();
    for (const s of workflows.summaries.values()) {
      if (s.kind === 'definition' || (s.mode === 'dynamic' && !s.parent)) rows.set(s.id, s.chat);
      if (s.kind !== 'run' || !runActive(s.status)) continue;
      const caller = workflows.caller(s);
      runs.push({
        id: s.id,
        mode: s.mode,
        chats:
          workflowChats.size > workflows.chats.size
            ? ownedChats(s).flatMap((id) => [id, ...startedOf(id).map((c) => c.id)])
            : ownedChats(s),
        ...(s.parent ? { parent: s.parent } : {}),
        ...(caller ? { caller } : {}),
        ...(s.definitionId ? { definitionId: s.definitionId } : {}),
        ...(s.chat ? { chat: s.chat } : {}),
        ...(s.createdAt ? { createdAt: s.createdAt } : {}),
      });
    }
    return placeSubchats(runs, {
      yours: (id) => conversationsById.has(id) && !hiddenChats.has(id),
      shows: (id) => {
        const chat = conversationsById.get(id);
        return !!chat && worksUnder(chat);
      },
      row: (id) => startedPlaces.hosts.get(id) ?? id,
      workflowRows: rows,
    });
  });
  // What Settings → Appearance has the sidebar list under rows (requested 2026-12-20): the
  // sub-agents of chats and the chats of runs, those chats alone, or nothing.
  const subchatsShown = $derived(appearance.settings.subchats);
  // Workflows that run now and that no chat of yours started follow the snoozed chats atop the
  // Active list (requested 2026-12-03); those a chat of yours started are under its row. With
  // nothing listed under rows, those lead it as before, but for the runs that work in the
  // background for their chat, which do only while they wait for you (requested 2026-12-01).
  const runsAtop = $derived(
    [
      ...subchatPlaces.atop,
      ...(subchatsShown === 'off'
        ? [...subchatPlaces.placed.keys()].filter((id) => {
            const s = workflows.summaries.get(id);
            return !!s && (s.questions > 0 || !workflows.background(s));
          })
        : []),
    ]
      .flatMap((id) => {
        const s = workflows.summaries.get(id);
        return s ? [s] : [];
      })
      .sort((a, b) => (b.createdAt ?? b.updatedAt).localeCompare(a.createdAt ?? a.updatedAt)),
  );
  const listedRuns = $derived.by(() => {
    const search = query.trim().toLowerCase();
    return search ? runsAtop.filter((s) => s.title.toLowerCase().includes(search)) : runsAtop;
  });
  /** Whether a run is on screen: its page, its chat, or the panel beside a chat. */
  function runShown(id: string) {
    return (
      (view === 'workflow' && (openedWorkflow === id || openedWorkflowRun === id)) ||
      (view === 'chat' && !!activeId && workflows.workflowOf(activeId)?.id === id) ||
      (view === 'chat' && !!chatWorkflow && panelRuns[chatWorkflow] === id)
    );
  }
  // The workflow a chat shows beside its graph: the one whose assistant or orchestrator it is, a
  // workflow chat about to become one, or for a chat a run started, its run's workflow (a static
  // run's saved workflow, else the run itself).
  const chatWorkflow = $derived.by(() => {
    if (!active) return currentScratch?.workflow?.id;
    const own = workflows.workflowOf(active.id);
    if (own) return own.id;
    if (!readOnlyChat) return undefined;
    const run = workflows.runOf(active.id);
    if (!run) return undefined;
    return run.mode !== 'dynamic' && run.definitionId && workflows.summaries.has(run.definitionId)
      ? run.definitionId
      : run.id;
  });
  // A workflow, static or dynamic, shows its graph in the chat's place, and its chat as a card at
  // the graph's left on demand (requested 2026-10-19). A new one shows the graph it starts with
  // beside its chat, open, until its first message makes it (requested 2026-10-20).
  const workflowDraft = $derived(
    view === 'chat' && !active && !!currentScratch?.workflow && !currentScratch.workflow.id,
  );
  const graphFirst = $derived(view === 'chat' && (!!chatWorkflow || workflowDraft));
  /**
   * Whether a workflow's chat card is open: as you left it, else as its kind shows it, a static
   * workflow's closed until you open it and a dynamic one's orchestrator open (requested
   * 2026-10-20).
   */
  const chatCardOpen = (id: string) =>
    workflowChatOpen[id] ?? workflows.summaries.get(id)?.mode === 'dynamic';
  const workflowChatShown = $derived(
    graphFirst && (workflowDraft || (!!chatWorkflow && chatCardOpen(chatWorkflow))),
  );
  // The chat a workflow's own chats lead back to: its assistant, or the orchestrator of a dynamic
  // workflow you started.
  const workflowHome = $derived.by(() => {
    if (!readOnlyChat || !chatWorkflow) return undefined;
    const summary = workflows.summaries.get(chatWorkflow);
    if (!summary?.chat || summary.chat === activeId || summary.parent) return undefined;
    return workspace.conversations.find((c) => c.id === summary.chat);
  });
  // A workflow chat keeps the workflows' own remembered agent.
  const workflowChat = $derived(!!currentScratch?.workflow || !!chatWorkflow);
  // The Workflow tab counts every run in progress that works for no other run, those a chat
  // started to work for it in the background included (requested 2026-12-20).
  const workflowsInProgress = $derived(subchatPlaces.roots.length);
  const workflowsWaiting = $derived(
    [...workflows.summaries.values()].some((s) => s.kind === 'run' && s.questions > 0),
  );
  // The sidebar switches between two modes (requested 2026-10-20, in place of a Workflows row that
  // unfolded the list): Agent, the chats, and Workflow, the list of workflows, each saved workflow
  // and each dynamic workflow you started, the newest first. The mode follows what is on screen,
  // and switching returns to what that mode showed last, else to a new chat or workflow.
  type SidebarMode = 'agent' | 'workflow';
  type Place = { chat: string } | { scratch: string } | { page: string; run?: string };
  let sidebarMode = $state<SidebarMode>('agent');
  const places: Partial<Record<SidebarMode, Place>> = {};
  $effect(() => {
    let mode: SidebarMode;
    if (view === 'workflow' && openedWorkflow) {
      mode = 'workflow';
      places.workflow = { page: openedWorkflow, run: openedWorkflowRun };
    } else if (view === 'chat') {
      mode = workflowChat ? 'workflow' : 'agent';
      places[mode] = activeId ? { chat: activeId } : { scratch: scratchId };
    } else return;
    if (mode === untrack(() => sidebarMode)) return;
    // A row that opened the other mode's chat or workflow leaves with its list: its mode's tab
    // keeps the focus.
    const focused = document.activeElement?.closest('#sidebar-agent, #sidebar-workflow');
    sidebarMode = mode;
    if (focused)
      void tick().then(() => {
        if (document.activeElement === document.body)
          document.getElementById(`mode-${mode}`)?.focus();
      });
  });
  /** Whether a chat shows a workflow: its assistant or orchestrator, or a chat its run started. */
  const showsWorkflow = (id: string) =>
    !!workflows.workflowOf(id) || (workflows.readOnly(id) && !!workflows.runOf(id));
  /** Shows what a mode showed last, while it is still there and still of that mode. */
  function returnTo(mode: SidebarMode) {
    const place = places[mode];
    if (!place) return false;
    if ('page' in place) {
      if (!workflows.summaries.has(place.page)) return false;
      expandWorkflow(place.page, place.run);
      return true;
    }
    if ('scratch' in place) {
      const scratch = scratches.find((s) => s.id === place.scratch);
      if (!scratch || !!scratch.workflow !== (mode === 'workflow')) return false;
      openScratch(scratch, false);
      return true;
    }
    const chat = workspace.conversations.find((c) => c.id === place.chat);
    if (!chat || showsWorkflow(chat.id) !== (mode === 'workflow')) return false;
    openConversation(chat);
    return true;
  }
  async function switchMode(mode: SidebarMode, refocus?: HTMLElement) {
    if (!loaded || (mode === sidebarMode && (view === 'chat' || view === 'workflow'))) return;
    // The phone's drawer stays open on the mode's list.
    const drawer = sidebarOpen;
    if (!returnTo(mode)) {
      if (mode === 'agent') newChat();
      else newWorkflowChat();
    }
    sidebarOpen = drawer;
    if (!refocus) return;
    await tick();
    refocus.parentElement?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
  }
  function modeKey(event: KeyboardEvent) {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const next =
      event.key === 'Home'
        ? 'agent'
        : event.key === 'End'
          ? 'workflow'
          : sidebarMode === 'agent'
            ? 'workflow'
            : 'agent';
    void switchMode(next, event.currentTarget as HTMLElement);
  }
  const listedWorkflows = $derived.by(() => {
    const search = query.trim().toLowerCase();
    const going = new Map<string, WorkflowSummary>();
    for (const summary of workflows.summaries.values())
      if (summary.kind === 'run' && summary.definitionId && runActive(summary.status)) {
        const known = going.get(summary.definitionId);
        if (!known || (summary.createdAt ?? '') > (known.createdAt ?? '')) going.set(summary.definitionId, summary);
      }
    return [...workflows.summaries.values()]
      .filter(
        (s) =>
          (s.kind === 'definition' || (s.mode === 'dynamic' && !s.parent)) &&
          (!search || s.title.toLowerCase().includes(search)),
      )
      .sort((a, b) => (b.createdAt ?? b.updatedAt).localeCompare(a.createdAt ?? a.updatedAt))
      .map((summary) => ({ summary, run: summary.kind === 'run' ? summary : going.get(summary.id) }));
  });
  /** Whether a workflow is on screen: beside its chat, as its graph, or as a page. */
  const workflowOnScreen = (id: string) =>
    (view === 'chat' && chatWorkflow === id) || (view === 'workflow' && openedWorkflow === id);
  /**
   * Opens a workflow, run or mission: a workflow or mission in its chat, with its graph beside it,
   * a run of a saved workflow in that workflow's panel, and any other run as a page of its own.
   */
  function openWorkflow(id: string) {
    if (!id) return;
    sidebarOpen = false;
    const summary = workflows.summaries.get(id);
    const owner =
      summary?.kind === 'run' && summary.mode !== 'dynamic' && summary.definitionId
        ? workflows.summaries.get(summary.definitionId)
        : undefined;
    const target = owner ?? summary;
    const chat = target?.chat
      ? workspace.conversations.find((c) => c.id === target.chat)
      : undefined;
    // A dynamic workflow another run started has no chat of yours: it opens as a page.
    if (chat && (target?.kind === 'definition' || (target?.mode === 'dynamic' && !target.parent))) {
      panelRuns[target.id] = owner ? id : undefined;
      // A workflow opens on its graph, its chat as its kind shows it.
      delete workflowChatOpen[target.id];
      openConversation(chat);
      return;
    }
    if (target?.kind === 'definition') {
      delete workflowChatOpen[target.id];
      panelRuns[target.id] = owner ? id : undefined;
      newWorkflowChat('workflow', target.id);
      return;
    }
    expandWorkflow(id);
  }
  /** Whether a workflow has a chat here to show: a run only when its orchestrator chat is. */
  function workflowHasChat(id: string) {
    const summary = workflows.summaries.get(id);
    return (
      summary?.kind !== 'run' ||
      (!!summary.chat && workspace.conversations.some((c) => c.id === summary.chat))
    );
  }
  /** Shows a chat of the workflow on screen in the chat card beside its graph. */
  function openWorkflowChat(id: string) {
    const conversation = workspace.conversations.find((c) => c.id === id);
    if (!conversation) return;
    openConversation(conversation);
    if (chatWorkflow) workflowChatOpen[chatWorkflow] = true;
  }
  // A chat of yours that becomes a workflow's (requested 2026-10-19): the assistant of a new static
  // workflow it builds from the conversation, or, when it runs on this computer, the orchestrator
  // of a new dynamic workflow that pursues what it asked for. Either leaves the chat lists and
  // shows its graph.
  let workflowMenu = $state(false);
  let makingWorkflow = $state(false);
  const workflowFromChatShown = $derived(
    !!active &&
      !readOnlyChat &&
      !chatWorkflow &&
      !hiddenChats.has(active.id) &&
      workflows.mode !== 'unavailable' &&
      (active.settings.provider === 'claude' || active.settings.provider === 'codex'),
  );
  const dynamicFromChat = $derived.by(() => {
    if (!active || !desktop() || !installation) return false;
    const connection = workspace.fleet.connections.find(
      (c) => c.id === active.settings.connectionId,
    );
    return !!connection && executionHost(workspace.fleet, connection.environmentId) === installation.id;
  });
  async function workflowFromChat(conversation: Conversation, mode: 'workflow' | 'mission') {
    workflowMenu = false;
    if (makingWorkflow || conversationRunning(conversation)) return;
    makingWorkflow = true;
    const actor = { kind: 'user' as const, ...(installation ? { environmentId: installation.id } : {}) };
    const instructions = (text: string) =>
      [conversation.settings.instructions.trim(), text].filter(Boolean).join('\n\n');
    try {
      if (mode === 'workflow') {
        const workflowId = crypto.randomUUID();
        const result = await workflows.saveDefinition(workflowId, null, {
          ...newDefinition(conversation.title.trim() || 'New workflow', actor),
          assistant: { conversationId: conversation.id },
        });
        if (!result.ok) throw new Error('The workflow could not be saved.');
        workflows.own(conversation.id);
        choose(conversation, {
          ...conversation.settings,
          instructions: instructions(assistantInstructions(workflowId)),
        });
        workflowChatOpen[workflowId] = true;
        await workflows.refresh();
        await sendWorkflowMessage(conversation.id, STATIC_FROM_CHAT);
      } else {
        if (!installation || !dynamicFromChat) return;
        const settings = conversation.settings;
        // Its goal is what the conversation asked for last.
        const asked = [...conversation.messages]
          .reverse()
          .find((m) => m.role === 'user' && !m.sentBy);
        const runId = await workflows.startMission({
          title: conversation.title,
          text: (asked && messageText(asked).trim()) || conversation.title,
          ...(conversation.location?.path ? { location: { ...conversation.location } } : {}),
          orchestrator: {
            provider: settings.provider,
            connectionId: settings.connectionId ?? '',
            model: settings.model,
            reasoning: settings.reasoning,
          },
          driver: { preferred: installation.id, elsewhere: true },
          actor,
          chat: {
            conversationId: conversation.id,
            environmentId: installation.id,
            ...(settings.connectionId ? { connectionId: settings.connectionId } : {}),
          },
        });
        workflows.own(conversation.id);
        workflowChatOpen[runId] = true;
        choose(conversation, { ...settings, instructions: instructions(ORCHESTRATOR_INSTRUCTIONS) });
        await sendWorkflowMessage(conversation.id, DYNAMIC_FROM_CHAT);
      }
    } catch (error) {
      notice = String(error).replace(/^Error: /, '');
    } finally {
      makingWorkflow = false;
    }
  }
  /**
   * Opens or closes a workflow's chat: a static workflow's assistant, else the chat that becomes
   * it, or a dynamic workflow's orchestrator.
   */
  function toggleWorkflowChat(workflowId: string) {
    if (chatCardOpen(workflowId) && view === 'chat') {
      workflowChatOpen[workflowId] = false;
      return;
    }
    const summary = workflows.summaries.get(workflowId);
    const own = summary?.chat
      ? workspace.conversations.find((c) => c.id === summary.chat)
      : undefined;
    if (own) {
      if (activeId !== own.id) openConversation(own);
    } else if (summary?.kind === 'run') return;
    else if (currentScratch?.workflow?.id !== workflowId || view !== 'chat')
      newWorkflowChat('workflow', workflowId);
    workflowChatOpen[workflowId] = true;
    void tick().then(() => composerInput?.focus());
  }
  /** Shows a workflow, run or mission as a page of its own, with a run of the workflow shown. */
  function expandWorkflow(id: string, run?: string) {
    openedWorkflow = id;
    openedWorkflowRun = run;
    view = 'workflow';
    sidebarOpen = false;
  }
  /**
   * A chat that starts a new workflow or mission, the one left with a draft if there is one;
   * with `id`, the chat that becomes that workflow's assistant.
   */
  function newWorkflowChat(mode: 'workflow' | 'mission' = workflowMode(), id?: string) {
    const kept = scratches.find((s) =>
      id ? s.workflow?.id === id : s.workflow && !s.workflow.id && s.filled,
    );
    if (kept) {
      openScratch(kept);
      return;
    }
    // On this computer, Standalone, with the agent chosen last for workflows.
    const here = installation
      ? computers.find((c) => c.environments.some((e) => e.id === installation!.id))
      : undefined;
    const computerId = here?.id ?? selectedComputerId;
    const location = computerId ? standaloneLocation(computerId) : undefined;
    newChat(workflowAgent().provider, undefined, location, location ? undefined : computerId, true, false, {
      mode,
      ...(id ? { id } : {}),
    });
  }
  /**
   * Saves a ready-made workflow and opens its graph in place of the new workflow's chat, which,
   * left empty, goes.
   */
  async function startPreset(id: PresetId) {
    const workflowId = crypto.randomUUID();
    const actor = { kind: 'user' as const, ...(installation ? { environmentId: installation.id } : {}) };
    try {
      const result = await workflows.saveDefinition(workflowId, null, presetDefinition(id, actor));
      if (!result.ok) throw new Error('The workflow could not be saved.');
      rememberWorkflowMode('workflow');
      await workflows.refresh();
      openWorkflow(workflowId);
    } catch (error) {
      notice = String(error).replace(/^Error: /, '');
    }
  }
  /** The arrow keys move between Workflow and Mission on a new workflow chat's welcome. */
  function workflowKindKey(event: KeyboardEvent, mode: 'workflow' | 'mission') {
    if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) return;
    event.preventDefault();
    const next = mode === 'mission' ? 'workflow' : 'mission';
    setWorkflowMode(next);
    void tick().then(() =>
      document.querySelector<HTMLElement>(`.workflow-kind [data-kind="${next}"]`)?.focus(),
    );
  }
  function setWorkflowMode(mode: 'workflow' | 'mission') {
    const scratch = scratches.find((s) => s.id === scratchId);
    if (!scratch?.workflow || scratch.workflow.id) return;
    scratch.workflow = { mode };
    rememberWorkflowMode(mode);
    const key = draftKey.scratch(scratch.id);
    const draft = drafts.get(key);
    if (draft) putDraft(key, draft);
  }
  const computerNameOf = (environmentId?: string) =>
    (environmentId &&
      (computers.find((c) => c.environments.some((e) => e.id === environmentId))?.name ??
        workspace.fleet.environments.find((e) => e.id === environmentId)?.name)) ||
    'A computer';
  const accountNameOf = (connectionId?: string) => {
    const connection = workspace.fleet.connections.find((c) => c.id === connectionId);
    return workspace.fleet.accounts.find((a) => a.id === connection?.accountId)?.name ?? '';
  };
  /** Deletes the chats a deleted run started, with those their agents started. */
  const deleteWorkflowChats = (owned: string[]) =>
    deleteChats([...new Set(owned.flatMap((id) => [id, ...startedOf(id).map((c) => c.id)]))]);
  /** Deletes these chats as deleting each would; `leave` opens a new chat for an open one. */
  async function deleteChats(ids: string[], leave = true) {
    const gone = new Set(ids);
    for (const conversation of workspace.conversations.filter((c) => gone.has(c.id))) {
      const reply = conversation.messages.find((m) => m.status === 'running');
      if (reply?.runId)
        await cancelRun(
          reply.runId,
          reply.settings?.connectionId ?? conversation.settings.connectionId,
          true,
        ).catch(() => {});
      dropQueue(conversation.id);
      await releaseConversation(conversation.id, conversation.settings.connectionId, true).catch(
        () => {},
      );
      forgetDraft(draftKey.chat(conversation.id));
      forgetChat(conversation.id);
    }
    const deleted = workspace.conversations.filter((c) => gone.has(c.id));
    workspace.conversations = workspace.conversations.filter((c) => !gone.has(c.id));
    if (leave && activeId && gone.has(activeId)) newChat();
    // Where the window holds its chats light, a save that names none would have the app read
    // every chat's file. The order a save names tells which chats went, and a sync takes those
    // its baseline holds and this window does not for deleted here.
    if (storeKeepsWork()) await persistSettings();
    else await persist();
    // A worktree one of them worked in goes too, unless it holds work nobody was asked about.
    for (const conversation of deleted) void dropWorktree(conversation).catch(() => {});
  }
  // A chat a workflow starts: an ordinary conversation, sent its first message through the reply
  // path the composer uses, without a title request.
  function beginWorkflowReply(
    conversation: Conversation,
    now: string,
    mission?: ChatSpec['mission'],
    refused?: () => void,
  ) {
    const { provider, model } = conversation.settings;
    const catalog = modelCache.get(modelScopeKey(conversation.settings))?.catalog ?? fallbackModels;
    void startReply(conversation, {
      now,
      modelName: selectedModelName(model, modelChoices(catalog, provider, model)),
      ...(mission ? { mission } : {}),
      ...(refused ? { refused } : {}),
    });
    // The reply's placeholder joins its chat before its request goes out.
    const reply = conversation.messages.at(-1);
    if (reply?.role !== 'assistant') throw new Error('The reply could not start.');
    return reply.id;
  }
  async function sendWorkflowMessage(id: string, text: string, workflow?: string) {
    const conversation = workspace.conversations.find((c) => c.id === id);
    if (!conversation) throw new Error('That chat is no longer here.');
    if (conversationRunning(conversation) || stopping[id] || takingOver[id])
      throw new Error('Its reply is still running.');
    const now = new Date().toISOString();
    if (conversation.archived) conversation.archived = false;
    endRewind(conversation);
    const askedThrough = workflow ? [workflow] : undefined;
    addUserMessage(conversation, { text, images: [], sentBy: 'workflow', askedThrough }, now);
    return { replyId: beginWorkflowReply(conversation, now) };
  }
  // Workflow chats whose process goes once their running reply ends, such as an orchestrator
  // that completed its mission from that reply, with whether their run ended
  // meanwhile, which closes them then.
  const releaseAfterReply = new Map<string, boolean>();
  /**
   * Ends a workflow chat's process between its replies, keeping what its work holds on its
   * computer (a worktree it claimed, a landing turn, its place on a merge train;
   * docs/promises/reservations.md) until `closed`, when its run ended, lets go of that too.
   */
  function releaseWorkflowChat(id: string, closed = false) {
    const conversation = workspace.conversations.find((c) => c.id === id);
    if (!conversation) return void releaseAfterReply.delete(id);
    const close = closed || releaseAfterReply.get(id) === true;
    if (conversationRunning(conversation) || queued[id]?.some((m) => !m.held))
      return void releaseAfterReply.set(id, close);
    releaseAfterReply.delete(id);
    const connectionId = conversation.settings.connectionId;
    void (
      close ? closeConversation(id, connectionId) : releaseChatProcess(id, connectionId)
    ).catch(() => {});
  }
  async function startWorkflowChat(spec: ChatSpec) {
    // A chat a driver created before it stopped continues where it is.
    if (workspace.conversations.some((c) => c.id === spec.id))
      return sendWorkflowMessage(spec.id, spec.text);
    const now = new Date().toISOString();
    const location = spec.location ? insideDistribution(workspace.fleet, spec.location) : undefined;
    // It stays out of the chat lists from the start, before its run is written.
    workflows.own(spec.id);
    workspace.conversations.unshift({
      id: spec.id,
      // A step names no auto-compaction size, so its chat starts with its agent's.
      settings:
        spec.settings.autoCompactTokens === undefined
          ? withStartingSize(spec.settings, workspace.autoCompactDefaults)
          : { ...spec.settings },
      ...(location ? { location: { ...location } } : {}),
      title: spec.title,
      titleStatus: 'fallback',
      createdAt: now,
      updatedAt: now,
      messages: [],
    });
    const conversation = workspace.conversations.find((c) => c.id === spec.id)!;
    addUserMessage(conversation, { text: spec.text, images: [], sentBy: 'workflow' }, now);
    return { replyId: beginWorkflowReply(conversation, now, spec.mission) };
  }
  // Where a workflow's step or agent runs when it names no place: this computer.
  const workflowPlace = (location?: ChatLocation) =>
    location ??
    (installation
      ? { computerId: installation.computerId, environmentId: installation.id, path: '' }
      : undefined);
  const balancingLeftOut = () =>
    workspace.preferences.balanceAccounts
      ? excludedConnections(workspace.preferences, workspace.fleet)
      : new Set<string>();
  function workflowReadiness(settings: ChatSettings, location?: ChatLocation): Readiness {
    const connection = workspace.fleet.connections.find((c) => c.id === settings.connectionId);
    const environment =
      connection?.environmentId ??
      (location ? (location.executionEnvironmentId ?? location.environmentId) : installation?.id);
    if (environment && !environmentOnline(environment))
      return { ready: false, reason: `Waiting for ${computerNameOf(environment)}` };
    if (!settings.connectionId) {
      // None of the accounts that may take it can answer: name one it waits for.
      const may = workflowCandidates(
        locationConnections(workspace.fleet, workflowPlace(location), settings.provider),
        balancingLeftOut(),
      );
      const waiting = may.find((c) => needsSignIn(c.id)) ?? may[0];
      return {
        ready: false,
        reason: !waiting
          ? `No ${providers[settings.provider].name} account on ${computerNameOf(environment)}`
          : needsSignIn(waiting.id)
            ? `${accountNameOf(waiting.id)} needs sign-in`
            : `Waiting for ${accountNameOf(waiting.id) || 'its account'}`,
        account: true,
      };
    }
    // An account that cannot answer until someone acts on it, which another may take over from.
    if (!connection)
      return { ready: false, reason: 'Its account is no longer connected', account: true };
    if (needsSignIn(settings.connectionId))
      return {
        ready: false,
        reason: `${accountNameOf(settings.connectionId)} needs sign-in`,
        account: true,
      };
    if (!readyToSend({ settings, location } as Conversation))
      return { ready: false, reason: `Waiting for ${accountNameOf(settings.connectionId) || 'its account'}` };
    return { ready: true };
  }
  function workflowLeastUsed(
    provider: ProviderId,
    location: ChatLocation | undefined,
    model: string,
    exclude: string[] = [],
  ) {
    // With balancing on, only the accounts Settings keeps there take part, wherever it keeps one.
    const candidates = workflowCandidates(
      locationConnections(workspace.fleet, workflowPlace(location), provider),
      balancingLeftOut(),
      (c) => !exclude.includes(c.id) && canChooseConnection(c.id) && !needsSignIn(c.id),
    );
    const ready = candidates.filter((c) => connectionStatus(c.id)?.auth === 'ready');
    const pool = ready.length ? ready : candidates;
    if (!pool.length) return undefined;
    const accounts = new Map(workspace.fleet.connections.map((c) => [c.id, c.accountId]));
    const activity = accountActivity(workspace.conversations, (id) => accounts.get(id));
    return balancedAccount(
      pool.map((c) => {
        const settings = { provider, model: '', connectionId: c.id };
        const snapshot = snapshotFor(usageSnapshots, settings);
        if (!snapshot) void refreshUsage(settings);
        return {
          connectionId: c.id,
          snapshot,
          running: activity.get(c.accountId)?.running ?? 0,
          lastUsed: activity.get(c.accountId)?.lastUsed ?? 0,
        };
      }),
      { provider, model },
      Date.now(),
    );
  }
  function recentFolders(environmentId: string) {
    return [
      ...new Set(
        (workspace.preferences.recentLocations ?? [])
          .filter((l) => (l.executionEnvironmentId ?? l.environmentId) === environmentId && l.path)
          .map((l) => l.path),
      ),
    ];
  }
  const serverEnvironment = (environmentId: string) =>
    (environmentId === installation?.id && !!installation?.server) ||
    !!presence.find((p) => p.environmentId === environmentId)?.features?.includes('server');
  const workflowHost: WorkflowHost = {
    self: () => ({
      environmentId: installation!.id,
      computerId: installation!.computerId,
      server: !!installation!.server,
      name: computerNameOf(installation!.id),
    }),
    now: () => Date.now(),
    fleet: () => workspace.fleet,
    online: (environmentId) => environmentOnline(environmentId),
    conversation: (id) => workspace.conversations.find((c) => c.id === id),
    conversations: () => workspace.conversations,
    startChat: startWorkflowChat,
    sendToChat: sendWorkflowMessage,
    async steerChat(id, text) {
      const reply = workspace.conversations.find((c) => c.id === id)?.messages.at(-1);
      if (reply?.role !== 'assistant' || reply.status !== 'running' || !reply.runId)
        throw new Error('Its reply has ended.');
      await steerRun(reply.runId, { id: crypto.randomUUID(), text }, reply.settings?.connectionId);
    },
    async stopChat(id) {
      const conversation = workspace.conversations.find((c) => c.id === id);
      const reply = conversation?.messages.find((m) => m.status === 'running');
      if (!conversation || !reply?.runId) return;
      if (runs[id] === reply.runId) stopping[id] = true;
      await cancelRun(reply.runId, reply.settings?.connectionId ?? conversation.settings.connectionId);
    },
    releaseChat: releaseWorkflowChat,
    switchAccount(id, connectionId) {
      const conversation = workspace.conversations.find((c) => c.id === id);
      if (!conversation) return;
      choose(conversation, { ...conversation.settings, connectionId });
      void persistChat(id);
    },
    readiness: workflowReadiness,
    usage: (connectionId, provider) =>
      snapshotFor(usageSnapshots, { provider, model: '', connectionId }),
    refreshUsage: (connectionId, provider) =>
      void refreshUsage({ provider, model: '', connectionId }, true),
    leastUsed: workflowLeastUsed,
    screens: { run: runScreenAction, load: loadScreenData, save: saveScreenData },
    commands: {
      start: async ({ environmentId, owner, ...command }) =>
        (await startWorkflowCommand(environmentId, owner, command)).id,
      poll: workflowCommandOutcome,
      stop: async (environmentId, owner, job) => void (await stopScreenJob(environmentId, owner, job)),
    },
    createRun: (id, run) => workflows.createRun(id, run),
    knownRun: (id) => workflows.knownRun(id),
    definition: (id) => workflows.definition(id),
    computers: () =>
      computers.flatMap((view) => {
        const environment = view.environments[0];
        if (!environment) return [];
        const at = { computerId: environment.computerId, environmentId: environment.id, path: '' };
        return [
          {
            environmentId: environment.id,
            computerId: environment.computerId,
            name: view.name,
            platform: environment.platform,
            online: environmentOnline(environment.id),
            server: serverEnvironment(executionHost(workspace.fleet, environment.id)),
            providers: providerIds.filter((p) =>
              locationConnections(workspace.fleet, at, p).some(
                (c) => connectionStatus(c.id)?.installed !== false,
              ),
            ),
            folders: recentFolders(environment.id),
          },
        ];
      }),
    accounts: () =>
      workspace.fleet.connections.flatMap((c) => {
        const account = workspace.fleet.accounts.find((a) => a.id === c.accountId);
        if (!account) return [];
        const status = connectionStatus(c.id);
        return [
          {
            connectionId: c.id,
            name: account.name,
            provider: account.provider,
            environmentId: c.environmentId,
            ready: status?.auth === 'ready' && !!status.installed && environmentOnline(c.environmentId),
            detail: status?.detail ?? 'Not checked yet',
          },
        ];
      }),
  };
  // What the tools agents start chats with read and do here (src/lib/chat-tools.ts).
  const accountExhausted = (provider: ProviderId, connectionId: string, model: string) =>
    exhaustedUntil(
      snapshotFor(usageSnapshots, { provider, model: '', connectionId }),
      { provider, model },
      Date.now(),
    );
  const startHost: ChatHost = {
    self: () => workflowHost.self(),
    now: () => Date.now(),
    conversation: (id) => conversationsById.get(id),
    conversations: () => workspace.conversations,
    computers: () => workflowHost.computers(),
    accounts: () => workflowHost.accounts(),
    usage: (connectionId, provider) => workflowHost.usage(connectionId, provider),
    connections: (location, provider) =>
      locationConnections(workspace.fleet, location, provider).map((c) => ({
        id: c.id,
        name: accountNameOf(c.id),
      })),
    newAccount(provider, location, model, starter) {
      const here = locationConnections(workspace.fleet, location, provider);
      // With balancing on, new chats start on the least used account; without it on the one last
      // chosen, which for the starter's own provider is the starter's.
      const chosen = workspace.preferences.balanceAccounts
        ? undefined
        : (here.find((c) => c.id === starter)?.id ?? preferredConnection(provider, location));
      const answers =
        !!chosen &&
        !accountExhausted(provider, chosen, model) &&
        workflowReadiness(
          { provider, model, reasoning: '', instructions: '', connectionId: chosen },
          location,
        ).ready;
      return answers
        ? chosen
        : (workflowLeastUsed(provider, location, model) ?? chosen ?? here[0]?.id);
    },
    remembered(provider, model) {
      const settings = settingsFor(workspace.preferences, provider);
      return model === undefined
        ? { model: settings.model, reasoning: settings.reasoning }
        : { model, reasoning: workspace.preferences.reasoningByProvider[provider]?.[model] ?? '' };
    },
    async models(provider, connectionId) {
      const known = await catalogOf(provider, connectionId);
      return {
        listed: !!known,
        models: (known ?? fallbackModels)[provider].map((m) => ({
          id: m.id,
          name: m.name,
          levels: m.reasoningLevels,
        })),
      };
    },
    readiness: workflowReadiness,
    async freshUsage(ids) {
      const due = workspace.fleet.connections.flatMap((c) => {
        const provider = workspace.fleet.accounts.find((a) => a.id === c.accountId)?.provider;
        if (!provider || !ids.includes(c.id)) return [];
        const settings = { provider, model: '', connectionId: c.id };
        const read = snapshotFor(usageSnapshots, settings);
        const recent = !!read && !read.kept && Date.now() - read.checkedAt * 1000 < 180_000;
        return recent ? [] : [settings];
      });
      await within(Promise.all(due.map((settings) => refreshUsage(settings))), 20_000);
    },
    neverWoken,
    start: startForAgent,
    async send(id, text, from, settings) {
      const conversation = conversationsById.get(id);
      if (!conversation) throw new Error('That chat is no longer here.');
      const now = new Date().toISOString();
      if (conversation.archived) conversation.archived = false;
      endRewind(conversation);
      choose(conversation, settings);
      const senders = [{ chatId: from.id, name: from.title }];
      addUserMessage(conversation, { text, images: [], senders }, now);
      beginWorkflowReply(conversation, now);
      if (activeId === id) void scrollToEnd(true);
    },
    stop: (id) => workflowHost.stopChat(id),
  };
  /** The models an account's CLI lists, asked again at most every five minutes, or none known. */
  async function catalogOf(provider: ProviderId, connectionId?: string) {
    const settings = { ...settingsFor(workspace.preferences, provider), connectionId };
    const cached = modelCache.get(modelScopeKey(settings));
    if (cached) return cached.catalog;
    if (!canQueryConnection(connectionId, provider)) return undefined;
    return (await within(requestModels(settings), 15_000).catch(() => undefined)) ?? undefined;
  }
  /** Starts a chat for an agent of another (src/lib/chat-tools.ts), and its first reply. */
  async function startForAgent(spec: StartSpec) {
    const starter = conversationsById.get(spec.startedBy.chatId);
    const now = new Date().toISOString();
    const location = spec.location ? insideDistribution(workspace.fleet, spec.location) : undefined;
    workspace.conversations.unshift({
      id: spec.id,
      settings: withStartingSize(spec.settings, workspace.autoCompactDefaults),
      ...(location ? { location: { ...location } } : {}),
      ...(spec.worktree ? { worktree: $state.snapshot(spec.worktree) } : {}),
      startedBy: spec.startedBy,
      title: spec.title,
      titleStatus: 'fallback',
      createdAt: now,
      updatedAt: now,
      messages: [],
    });
    const conversation = workspace.conversations.find((c) => c.id === spec.id)!;
    const senders = [{ chatId: spec.startedBy.chatId, name: starter?.title ?? '' }];
    addUserMessage(conversation, { text: spec.text, images: [], senders }, now);
    beginWorkflowReply(conversation, now);
  }
  // The replies at work for chats this computer runs, whichever computer runs the replies, where
  // its app does not follow them itself.
  $effect(() => {
    if (!loaded || !desktop() || appRunsWorkflows()) return;
    for (const c of workspace.conversations) {
      const starter = runForStarter(c) && conversationsById.get(c.startedBy!.chatId);
      if (starter && chatHost(starter) === installation?.id) untrack(() => chatCalls.follow(c));
    }
  });
  // A chat_wait answers once none of the chats it waits for replies any more.
  $effect(() => {
    for (const wait of chatCalls.waits) {
      const working = wait.chats.some((id) => {
        const chat = conversationsById.get(id);
        return !!chat && conversationRunning(chat);
      });
      if (!working) untrack(() => void chatCalls.settle(wait));
    }
  });
  // When a chat may be woken again whose wake came to nothing, as another reply of it began first.
  const wakesAgain = new Map<string, number>();
  /**
   * Wakes each chat whose own reply ended and whose agent has not heard what chats it started
   * brought: it goes on with their replies as its next message. What the user queued goes first.
   */
  function wakeStarters() {
    if (!loaded || !desktop() || appRunsWorkflows()) return;
    const ready = (c: Conversation) =>
      mayWake(c) &&
      canSendQueued(c) &&
      !takingOver[c.id] &&
      !queued[c.id]?.some((message) => !message.held) &&
      Date.now() >= (wakesAgain.get(c.id) ?? 0);
    const due = chatCalls.due(ready);
    if (due.length)
      untrack(() => {
        for (const { starter, chats } of due) {
          const now = new Date().toISOString();
          const text = reportsOf(startHost, chats);
          const owed = Object.fromEntries(chats.map((c) => [c.id, chatCalls.unheard[c.id]]));
          chatCalls.heard(chats.map((c) => c.id));
          addUserMessage(starter, { text, images: [], senders: endedSenders(chats) }, now);
          beginWorkflowReply(starter, now, undefined, () => {
            wakesAgain.set(starter.id, Date.now() + 5_000);
            chatCalls.owe(owed);
          });
          if (activeId === starter.id) void scrollToEnd(true);
        }
      });
  }
  $effect(wakeStarters);
  const workflowPickers = $derived<WorkflowPickers>({
    computers: computers.flatMap((view) =>
      view.environments[0]
        ? [
            {
              id: view.environments[0].id,
              name: view.name,
              ...(environmentOnline(view.environments[0].id) ? {} : { detail: 'Offline' }),
            },
          ]
        : [],
    ),
    location: (environmentId) => {
      const environment = workspace.fleet.environments.find((e) => e.id === environmentId);
      return environment
        ? { computerId: environment.computerId, environmentId: environment.id }
        : undefined;
    },
    folders: recentFolders,
    accounts: (provider, environmentId) =>
      workspace.fleet.connections.flatMap((c) => {
        const account = workspace.fleet.accounts.find((a) => a.id === c.accountId);
        return c.environmentId === environmentId && account?.provider === provider
          ? [{ id: c.id, name: account.name }]
          : [];
      }),
    models: (provider, connectionId) => {
      const catalog =
        modelCache.get(modelScopeKey({ provider, connectionId: connectionId || undefined }))
          ?.catalog ?? fallbackModels;
      return modelChoices(catalog, provider, '').map((m) => ({
        id: m.id,
        name: m.name,
        levels: m.reasoningLevels,
        persistent: m.persistent,
      }));
    },
    chats: () =>
      workspace.conversations
        .filter((c) => !hiddenChats.has(c.id))
        .map((c) => ({ id: c.id, name: c.title })),
    screens: (environmentId) =>
      Object.values(screenShelves)
        .flatMap((shelf) => shelf.screens)
        .filter((s) => s.environmentId === environmentId)
        .map((s) => ({ id: s.id, name: s.title })),
    workflows: () =>
      [...workflows.summaries.values()]
        .filter((s) => s.kind === 'definition')
        .map((s) => ({ id: s.id, name: s.title })),
    computerName: computerNameOf,
    accountName: accountNameOf,
    balancing: !!workspace.preferences.balanceAccounts,
    here: installation?.id ?? '',
    drivers: workspace.fleet.environments
      .filter((e) => !e.discoveredOn && e.platform !== 'wsl')
      .map((e) => ({
        id: e.id,
        name: computerNameOf(e.id),
        server: serverEnvironment(e.id),
        ...(environmentOnline(e.id) ? {} : { detail: 'Offline' }),
      })),
    defaultDriver:
      desktop() && installation
        ? installation.id
        : (workspace.fleet.environments.find(
            (e) => !e.discoveredOn && serverEnvironment(e.id) && environmentOnline(e.id),
          )?.id ??
          workspace.fleet.environments.find((e) => !e.discoveredOn && environmentOnline(e.id))
            ?.id ??
          ''),
  });
  // Where a new dynamic workflow's orchestrator will run, and on which account, as its card says.
  const draftOrchestrator = $derived(
    workflowDraft && currentScratch?.workflow?.mode === 'mission'
      ? [
          computerNameOf(missionDriver?.preferred ?? workflowPickers.defaultDriver),
          accountNameOf(selectedSettings.connectionId),
        ]
          .filter(Boolean)
          .join(' · ')
      : '',
  );

  let relayRestorePending = $state(true);
  let notificationTarget = $state<string>();
  function followNotification() {
    if (!notificationTarget || !loaded) return;
    if (notificationTarget.startsWith('workflow:')) {
      openWorkflow(notificationTarget.slice('workflow:'.length));
      notificationTarget = undefined;
      if (notificationWorkflow(window.location.hash))
        history.replaceState(null, '', window.location.pathname + window.location.search);
      return;
    }
    const alerted = comparisonsByChat.get(notificationTarget);
    const target = alerted ? leadChat(alerted) : notificationTarget;
    const conversation = workspace.conversations.find((c) => c.id === target);
    if (!conversation) return; // A cold start may still be downloading the checkpoint.
    if (alerted) delete comparisonRunOpen[alerted.id];
    // Unsent drafts stay with their own chat. Only an image still being read waits for it.
    if (activeId !== conversation.id && imagesLoading) return;
    notificationTarget = undefined;
    if (activeId !== conversation.id) openConversation(conversation, { latest: true });
    else {
      view = 'chat';
      sidebarOpen = false;
    }
    if (notificationConversation(window.location.hash))
      history.replaceState(null, '', window.location.pathname + window.location.search);
  }
  let relayRestoreBusy = false;
  let relaySelectionVersion = 0;
  async function restoreRelayConnection() {
    if (!loaded || relayRestoreBusy) return;
    relayRestoreBusy = true;
    const version = relaySelectionVersion;
    try {
      const connected = await resumeRelay();
      if (version !== relaySelectionVersion) return;
      relayRestorePending = false;
      paired = connected;
      syncError = '';
      if (connected) await syncNow();
    } catch (error) {
      if (version !== relaySelectionVersion) return;
      if (error instanceof BrowserWorkspaceStorageError) {
        loaded = false;
        paired = false;
        relayRestorePending = false;
        storageError = error.message;
        syncError = error.message;
        return;
      }
      relayRestorePending = true;
      syncError =
        desktop() ||
        (error instanceof Error && /Pair this device|Relay data was replaced/.test(error.message))
          ? String(error).replace(/^Error: /, '')
          : 'Server unavailable. Reconnecting automatically…';
    } finally {
      relayRestoreBusy = false;
    }
  }

  $effect(() => {
    // Track only the visible chat selection, never streamed workspace content.
    loaded;
    view;
    activeId;
    untrack(() => {
      void publishNotificationView();
    });
  });
  onMount(() => {
    let disposed = false;
    // A workflow's chats end without an alert of their own, and its runs' chats raise none.
    setQuietChats(
      () => {
        // The runs of a comparison end quietly but the last, which announces them all.
        const quiet = new Set(workflowChats);
        const list = workspace.comparisons ?? [];
        for (const comparison of list)
          for (const run of comparison.runs)
            if (quietRun(run.conversationId, workspace.conversations, list, monitored.chats))
              quiet.add(run.conversationId);
        return quiet;
      },
      () => workflows.isolated,
    );
    // The app's icon leaves a workflow's chats out of its count, as the chat lists do.
    setUnlistedChats(() => workflows.chats);
    // A chat its monitors keep at work has not finished: no alert yet, and no place in that count.
    setMonitoredChats(monitored);
    // A comparison on screen shows every run: none needs an alert of its own.
    setShownTogether((id) => {
      const comparison = comparisonsByChat.get(id);
      return comparison && comparisonGrid && leadChat(comparison) === id
        ? comparison.runs.map((run) => run.conversationId)
        : [];
    });
    const stopAccountUpdates = watchAccountUpdates(applyAccountUpdate);
    const stopBackgroundWork = watchBackgroundWork(applyBackgroundWork);
    // Replies chats' CLIs begin by themselves, for messages other chats sent them and for their
    // background work's reports: those heard before the replies a reload left running are taken
    // up wait for them.
    let heardPeerReplies: PeerReply[] | undefined = [];
    const stopPeerReplies = watchPeerReplies((reply) => {
      if (heardPeerReplies) heardPeerReplies.push(reply);
      else takePeerReply(reply);
    });
    // Replies this computer's app begins by itself: queued messages, chats it goes on with and
    // those other devices ask for.
    const stopBegunReplies = watchBegunReplies(takeBegunReply, (chat, reason) => {
      if (activeId === chat) notice = reason;
    });
    const stopDeviceWork = watchDeviceWork();
    const stopPcReservations = watchPcReservations((snapshot) => {
      pcReservations = snapshot.reservations;
      pcTurns = snapshot.turns;
      pcSlots = snapshot.slots;
      pcWaiting = snapshot.waiting;
      pcWaits = snapshot.waits;
      pcTrains = snapshot.trains;
      pcGrants = snapshot.grants;
      pcBuilds = snapshot.builds;
      pcWorks = snapshot.works;
      pcMessages = snapshot.messages;
    });
    const stopUsageRefresh = watchUsageRefresh(refreshUsageConnection);
    const stopNotificationView = watchNotificationView(
      () => (loaded && view === 'chat' ? activeId || undefined : undefined),
    );
    const stopBrowserSession = watchBrowserSession();
    const stopAnswers = watchAppAnswers();
    const stopRelayDrafts = watchRelayDrafts(() => void draftExchange.run());
    // What this computer's app synced, which the window takes in (src-tauri/core/src/relay_sync.rs).
    const stopAppSync = watchAppSync(
      (chats, removed, meta) => void adoptSynced(chats, removed, meta),
    );
    let stopNotifications = () => {};
    void watchDesktopNotifications((id) => {
      notificationTarget = id.startsWith('workflow:')
        ? `workflow:${notificationWorkflow(`#workflow=${id.slice(9)}`) ?? ''}`
        : notificationConversation(`#conversation=${id}`);
      followNotification();
    }).then((stop) => {
      if (disposed) stop();
      else stopNotifications = stop;
    });
    let stopAppUpdates = () => {};
    void watchAppUpdates((status) => (appUpdate = status)).then((stop) => {
      if (disposed) stop();
      else stopAppUpdates = stop;
    });
    let stopCliUpdates = () => {};
    void watchCliUpdates(applyCliUpdates).then((stop) => {
      if (disposed) stop();
      else stopCliUpdates = stop;
    });
    // Sign-ins outlive a reload: the host still waits on them and reports how they end.
    let stopSignIns = () => {};
    void watchSignIns(applySignIn).then((stop) => {
      if (disposed) stop();
      else stopSignIns = stop;
    });
    void listSignIns()
      .then((views) => views.forEach(applySignIn))
      .catch(() => {});
    const notificationHash = () => {
      const workflow = notificationWorkflow(window.location.hash);
      notificationTarget = workflow
        ? `workflow:${workflow}`
        : notificationConversation(window.location.hash);
      followNotification();
    };
    const notificationMessage = (event: MessageEvent) => {
      if (
        event.source !== navigator.serviceWorker.controller ||
        event.data?.type !== 'studio-notification-open'
      )
        return;
      const workflow = notificationWorkflow(event.data.hash);
      notificationTarget = workflow
        ? `workflow:${workflow}`
        : notificationConversation(event.data.hash);
      followNotification();
    };
    if (!desktop()) {
      notificationHash();
      window.addEventListener('hashchange', notificationHash);
      navigator.serviceWorker?.addEventListener('message', notificationMessage);
    }
    const network = () => {
      online = navigator.onLine;
    };
    network();
    window.addEventListener('online', network);
    window.addEventListener('offline', network);
    const stopViewport = trackMobileViewport();
    const stopDrawerSwipe = trackDrawerSwipe({
      enabled: () => mobile && !deletion && !conversationMenu,
      open: () => sidebarOpen,
      drawer: () => sidebarElement,
      move: (progress) => {
        if (progress === undefined && drawerDrag !== undefined) {
          drawerSettling = true;
          clearTimeout(drawerSettleTimer);
          drawerSettleTimer = setTimeout(() => (drawerSettling = false), 400);
        }
        drawerDrag = progress;
      },
      settle: (open) => {
        if (open !== sidebarOpen) void toggleSidebar(open);
      },
    });
    let focusTimer: ReturnType<typeof setTimeout>;
    const onReturn = () => {
      if (!loaded || document.visibilityState === 'hidden') return;
      if (paired) void syncNow();
      else void restoreRelayConnection();
      // The accounts were used meanwhile, here or elsewhere: a new chat still without a draft
      // compares them again.
      if (!draftFilled) refreshBalance();
      if (startFolder) void repositories.read(startFolder);
      if (localRunning) {
        if (pendingSignIns.size) void checkSignIn();
        return;
      }
      clearTimeout(focusTimer);
      focusTimer = setTimeout(() => {
        void refresh();
        if (view === 'chat') void refreshUsage();
        if (view === 'settings') refreshBalancedUsage();
      }, 250);
    };
    // Focus coming back from a claude.ai pane over the page never left the window.
    const onFocus = () => {
      if (!backFromClaudePage()) onReturn();
    };
    window.addEventListener('focus', onFocus);
    window.addEventListener('online', onReturn);
    document.addEventListener('visibilitychange', onReturn);
    // Save typed drafts right away when the window is left, hidden, or closed, and show them on
    // the device its reader goes on to.
    const saveDraftsOnLeave = () => {
      void saveDraftsNow();
      void draftExchange.run();
    };
    const saveDraftsWhenHidden = () => {
      if (document.visibilityState === 'hidden') saveDraftsOnLeave();
    };
    window.addEventListener('blur', saveDraftsOnLeave);
    window.addEventListener('pagehide', saveDraftsOnLeave);
    document.addEventListener('visibilitychange', saveDraftsWhenHidden);
    const loginPoll = setInterval(() => {
      if (pendingSignIns.size) void checkSignIn();
    }, 5000);
    const usagePoll = setInterval(() => {
      today = startOfDay(Date.now());
      if (loaded && document.visibilityState !== 'hidden') {
        if (view === 'chat') void refreshUsage();
        if (view === 'connections') void refreshAccountUsage();
        if (view === 'settings') refreshBalancedUsage();
      }
    }, 60_000);
    // A message sent right after midnight already belongs to the new day, so the day moves on as
    // it begins; the minute timer above covers a computer that slept through midnight.
    let dayTimer: ReturnType<typeof setTimeout>;
    const beginDay = () => {
      today = startOfDay(Date.now());
      const next = new Date(today);
      next.setDate(next.getDate() + 1);
      dayTimer = setTimeout(beginDay, next.getTime() - Date.now());
    };
    beginDay();
    const relayPoll = setInterval(() => {
      if (paired) void syncNow();
      else if (
        relayRestorePending &&
        online &&
        (desktop() || document.visibilityState !== 'hidden')
      )
        void restoreRelayConnection();
    }, 2500);
    const wslPoll = setInterval(() => {
      if (loaded && view === 'connections' && document.visibilityState !== 'hidden')
        void refreshWsl();
    }, 15_000);
    // No one opens a server's window, so it checks its CLIs and accounts on its own, for the
    // devices that run chats on it.
    const serverPoll = setInterval(() => {
      if (loaded && installation?.server && !localRunning && !workingForOthers()) void refresh();
    }, 5 * 60_000);
    // Nothing reports a reply this computer runs without its run, so it is looked for.
    const abandonPoll = setInterval(() => void endAbandonedReplies(), 10_000);
    // A chat a usage limit stopped goes on once the limit resets, from the computer running it.
    // So does an idle chat whose prompt cache is about to expire compact, where that is on.
    const continuePoll = setInterval(() => {
      continueLimitedChats();
      compactIdleChats();
      wakeStarters();
      tellWorkflows();
    }, 15_000);
    // Replies other devices asked for that ran on through a reload wait this long for the relay
    // to take their requests up again, then end here on their own.
    let jobResumeTimer: ReturnType<typeof setTimeout> | undefined;
    void (async () => {
      try {
        const local = await getInstallation();
        // Replies this computer still runs: a reloaded window follows them again, so they are
        // no interrupted ones. Listed before the workspace is read, so none ends unseen between.
        const live = await liveRuns().catch((): LiveRun[] => []);
        // Whether the app records the replies it runs itself, before any is followed again.
        await askRecordsReplies().catch(() => false);
        // And whether it starts them, which leaves it what their chats wait to send.
        await askSendsMessages().catch(() => false);
        // And whether it tells the other devices it is online and does what they ask.
        await askAnswersDevices().catch(() => false);
        // And whether it runs the workflows and follows the chats agents start.
        await askRunsWorkflows().catch(() => false);
        // What this start changes over what is saved, where the app completes the first save from
        // that: the save then sends those conversations instead of every one.
        const start: { unsaved?: Set<string>; lost?: number; kept?: Set<string> } = {};
        workspace = await loadWorkspace(local, live, start);
        // The messages whose work the app left in this computer's files as it read them.
        keptWork.clear();
        keptWork.add(start.kept ?? []);
        installation = local;
        if (installation && desktop()) registerInstallation(workspace.fleet, installation);
        // History lists the chats used from this start of the app until the next one under it.
        // A server's starts are no one's sessions.
        const started =
          desktop() && !installation?.server
            ? await appSession().catch(() => undefined)
            : undefined;
        // The chats whose end their starters have yet to hear of outlive a reload of the window.
        chatCalls.restore(!!started?.reloaded || live.length > 0);
        // The chats the app began a reply in before this window, such as with a queued message.
        const replying = new Set(live.flatMap((run) => (run.ended ? [] : [run.conversationId])));
        // Legacy chats retain a stable owning computer when the workspace is synchronized.
        for (const conversation of workspace.conversations) {
          // Start each app session with a clean Active list without changing chat recency. A
          // server starts with no one at its window and leaves everyone's chats where they are,
          // and a reloaded window is no new start of the app. A chat waiting to go on after a
          // usage limit stays: only the user puts one away (requested 2026-12-05). So does one
          // that replies now.
          if (
            desktop() &&
            !installation?.server &&
            !started?.reloaded &&
            !conversation.archived &&
            !replying.has(conversation.id) &&
            !goesOnByItself(conversation)
          ) {
            conversation.archived = true;
            start.unsaved?.add(conversation.id);
          }
          if (!conversation.location) {
            conversation.location = conversationLocation(
              conversation,
              workspace.fleet,
              installation,
            );
            start.unsaved?.add(conversation.id);
          }
        }
        const session = started &&
          installation && {
            id: started.id,
            startedAt: started.startedAt,
            environmentId: installation.id,
          };
        if (session && appSessionSchema.safeParse(session).success)
          workspace.appSessions = recordAppSession(
            workspace.appSessions,
            session,
            workspace.conversations,
          );
        draftComputerId =
          workspace.fleet.environments.find((e) => e.id === installation?.id)?.computerId ??
          installation?.computerId ??
          '';
        draftLocation = workspace.preferences.recentLocations?.find(
          (l) => locationConnections(workspace.fleet, l).length,
        );
        draftSettings = settingsFor(
          workspace.preferences,
          undefined,
          workspace.autoCompactDefaults,
        );
        // The readings this device kept, shown until the accounts are read again.
        usageSnapshots = loadUsageReadings(workspaceStorageScope(), knownConnections());
        await loadSavedDrafts();
        loaded = true;
        // A chat that waits to go on after a usage limit is judged by what its replies did.
        if (storeKeepsWork())
          for (const conversation of workspace.conversations)
            if (limitedReply(conversation)) void wholeChat(conversation.id);
        if (start.lost)
          notice =
            start.lost === 1
              ? 'One saved chat could not be read.'
              : `${start.lost} saved chats could not be read.`;
        estimateLimitUseSoon();
        // What chats deleted while this computer was away held here goes (src-tauri/core/src/leases.rs).
        // Chats moved to History as the app starts are not closed, and keep theirs.
        void pruneLeases(workspace.conversations.map((c) => c.id)).catch(() => {});
        // So do worktrees no chat works in any more (src-tauri/core/src/worktrees/chats.rs).
        void pruneWorktrees(
          workspace.conversations.flatMap((c) => (c.location?.path ? [{ ...c.location }] : [])),
        ).catch(() => {});
        // The baseline of this session: saved chats are read history, however they ended.
        noteFinishedChats();
        // A window built again opens the chat the old one showed, as a reload keeps its page.
        const reopened =
          started?.chat && workspace.conversations.find((c) => c.id === started.chat);
        if (reopened) openConversation(reopened);
        else if (!continueScratch()) newChat();
        if (installation)
          configureRuntime({
            installation,
            workspace: () => detached(workspace),
            // Its conversations as they sync and save, copies that share what did not change,
            // rather than a validation reading all of the live state (src/lib/detached.ts).
            shared: () =>
              sharedOf(
                sharedMeta(workspace),
                workspace.conversations.map((conversation) => chatCopy(conversation)),
              ),
            fleet: () => $state.snapshot(workspace.fleet),
            revision: () => localChanges,
            statuses: () => $state.snapshot(connectionStatuses),
            localRuns: () => Object.values(runs),
            monitoring: monitored.here,
            awaiting: () => [...awaitingStarted],
            replaceBrowserWorkspace: async (
              value,
              reason,
              preserveInitialNotification = false,
              unpublished,
              unsaved,
            ) => {
              workspaceSession++;
              takingBack = {};
              resetDrafts();
              forking = false;
              const previousView = view;
              workspace = value;
              snapshots.clear();
              forgetChatCopies();
              chatsWithWork.clear();
              workShown.clear();
              shownWork.clear();
              workHere = undefined;
              workReading++;
              // Another workspace's replies are history here, not news.
              finishedChats = {};
              monitored.forget();
              observeFinishedChats = createFinishedChatTracker();
              noteFinishedChats();
              connectionStatuses = {};
              cliInventories = {};
              presence = [];
              presenceHeard = false;
              modelGeneration++;
              modelCache.clear();
              modelRequests.clear();
              models = structuredClone(fallbackModels);
              // The readings this workspace kept on this device, shown until its accounts are
              // read again; none for a workspace this browser left.
              clearTimeout(usageSaveTimer);
              usageSaveTimer = undefined;
              usageSnapshots = loadUsageReadings(workspaceStorageScope(), knownConnections());
              usageLoading = {};
              usageErrors = {};
              draftComputerId = '';
              repositories.clear();
              starting = {};
              switching = null;
              worktreeDialog = null;
              selectingLocation = false;
              preparingCommand = false;
              runs = {};
              stopping = {};
              steeringPending = {};
              artifactViews = {};
              subagentViews = {};
              replyOpens = createReplyOpens();
              recalls.clear();
              sidebarOpen = false;
              folderBrowserOpen = false;
              contextOpen = false;
              timeReportOpen = null;
              costsShown = costChoices();
              limitChats = undefined;
              limitUseRead = undefined;
              limitThread.clear();
              editorOpen = false;
              templatesOpen = false;
              conversationMenu = null;
              deletion = null;
              deleting = false;
              deletionError = '';
              if (!preserveInitialNotification) notificationTarget = undefined;
              collapsedGroups = {};
              foldedSubchats = {};
              chatCalls.restore(false);
              query = '';
              notice = '';
              screenShelves = {};
              openedScreen = undefined;
              keptScreens = [];
              newChat();
              view = previousView === 'screen' ? 'chat' : previousView;
              if (reason !== undefined) {
                ++relaySelectionVersion;
                paired = false;
                relayRestorePending = false;
                syncError = reason;
                syncNotice = '';
                syncStatus = '';
              }
              await loadSavedDrafts();
              // What this device changed and had not published, saved with its copy, is all it
              // has to publish: the rest is what it received, which follows the relay.
              if (unpublished) {
                marks.resume(unpublished);
                // Its saved copy holds every conversation but those the read changed, which alone
                // are written again: writing all of them at each start took as much memory on a
                // phone again as the workspace itself (2026-12-09).
                if (unsaved && loaded) {
                  marks.received();
                  marks.saved(unsaved);
                  await flushWorkspace();
                } else await persist(false);
              } else await persist();
            },
            checkpointRun: async (request, event, status, error) => {
              const conversation = workspace.conversations.find(
                (c) => c.id === request.conversationId,
              );
              // A message that took over a reply waiting for background work joins the
              // conversation as the host confirms, here as on the device that sent it.
              if (conversation && event?.kind === 'takeover')
                joinTakeOver(conversation, request);
              const message = conversation?.messages.find((m) => m.id === request.assistantId);
              if (!conversation || !message) return;
              // This computer's app records the replies it runs, those for other devices included.
              const recorded = appRecordsReplies();
              if (recorded) recordingReply(conversation.id, message.id, !status);
              let clock = false;
              if (event) {
                hearWait(request.runId, event);
                if (hearDraft(request.runId, event)) {
                  if (activeId === conversation.id) void scrollToEnd(true);
                  return;
                }
                clock =
                  applyReported(conversation, message, event, { here: true, sent: false }) ===
                  'clock';
                if (event.kind === 'screen' && event.screen)
                  screenSaved(event.screen.environmentId);
              }
              if (status) {
                message.status = status;
                message.error = error;
                delete message.backgroundWait;
                delete message.awaits;
                delete message.resting;
                delete heardWaits[request.runId];
                delete questionDrafts[request.runId];
                conversation.updatedAt = new Date().toISOString();
                if (status === 'complete') openDelivered(conversation.id, message);
                planContinue(conversation, message);
                noteFinishedChats();
                if (activeId === conversation.id) void scrollToEnd();
                await persistChat(conversation.id);
                return;
              }
              // This computer runs the reply for another device, so its progress goes out with
              // every poll. Like a reply started here, it saves at once only what a reader must
              // not lose, and the rest with the next save instead of once per event. Each event
              // changes this one message, and a call's running time goes out without hurry.
              localChanges++;
              if (recorded) marks.recorded(conversation.id, message.id, clock);
              else if (clock) marks.quiet(conversation.id, message.id);
              else marks.chat(conversation.id, message.id);
              if (event && savesAtOnce(event) && !recorded) saveSoon(conversation.id, message.id);
              if (event?.kind === 'progress' && event.interim) noteFinishedChats();
              if (activeId === conversation.id) void scrollToEnd(true);
            },
            apply: async (value) => {
              applySharedMeta(workspace, value);
              const kept = new Set(value.conversations.map((c) => c.id));
              const deleted = workspace.conversations.filter((c) => !kept.has(c.id));
              // Preserve active object identities while network responses arrive.
              // Where the window holds its chats light, each comes in light, and those that show
              // their work or hold it now are given it back.
              const shown = storeKeepsWork() ? shownChats() : undefined;
              const keeps = value.conversations.map(
                (c) => !!shown && (shown.has(c.id) || chatsWithWork.has(c.id)),
              );
              workspace.conversations = value.conversations.map((incoming) => {
                const existing = workspace.conversations.find((c) => c.id === incoming.id);
                const light = entering(incoming);
                return existing ? replaceFields(existing, keepWork(light, existing)) : light;
              });
              if (shown)
                workspace.conversations.forEach((live, index) => {
                  if (keeps[index] || untrack(() => workBusy(live)))
                    holding(live, value.conversations[index]);
                });
              if (activeId && kept.has(activeId)) followReceived();
              releaseDeleted(deleted.map((c) => c.id));
              dropDeleted(deleted);
              // A conversation deleted on another device takes its unsent draft along.
              const chats = new Set(workspace.conversations.map((c) => draftKey.chat(c.id)));
              for (const key of [...drafts.keys()])
                if (key.startsWith('chat:') && key !== composerDraftKey && !chats.has(key))
                  forgetDraft(key);
              // Received from the relay, so nothing new to send back.
              noteFinishedChats();
              await persist(false);
              refreshNewConnections();
            },
            chat: (id) => {
              const conversation = workspace.conversations.find((c) => c.id === id);
              return conversation && chatCopy(conversation);
            },
            chatIds: () => {
              const ids = workspace.conversations.map((c) => c.id);
              // Copies of conversations this device no longer holds have no further use.
              snapshots.keep(ids);
              keepChatCopies(ids);
              return ids;
            },
            meta: () => sharedMeta(workspace),
            takeUnsynced: () => marks.takeUnsynced(),
            restoreUnsynced: (changes) => marks.restoreUnsynced(changes),
            // The Viewer saves which of its changes the relay does not hold yet with its copy.
            settleUnsynced: () => {
              if (marks.settleUnsynced() && !desktop()) saveLocalSoon();
            },
            pendingChanges: () => marks.pending(),
            flush: flushPending,
            kept: (messageId) => keptWork.has(messageId),
            wholeHere: (chatId) => chatsWithWork.has(chatId),
            // Only the conversations a sync merged, so an unrelated chat is never rewritten.
            openChat: () => activeId ?? undefined,
            applyChats: (upsert, remove, meta, wholes) => takeChats(upsert, remove, meta, wholes),
            adoptSynced,
            followReply: (runId) => followLiveReply(runId),
          });
        // Replies that ran on while the window reloaded, followed again from their start. Those
        // another device asked for go on publishing their requests once the relay answers, where
        // this window does that rather than the app.
        const publishes = (run: LiveRun) => run.job && !appAnswersDevices();
        const jobs = live.filter(publishes).map((run) => run.runId);
        for (const run of liveInChatOrder(live.filter((run) => !publishes(run))))
          if ((run.peer || run.report) && run.conversationId)
            takePeerReply({
              runId: run.runId,
              conversationId: run.conversationId,
              peer: run.peer,
              report: run.report,
            });
          else followLiveReply(run.runId, run.ended ? undefined : run.conversationId, run.job);
        for (const reply of heardPeerReplies?.splice(0) ?? [])
          if (!live.some((run) => run.runId === reply.runId)) takePeerReply(reply);
        heardPeerReplies = undefined;
        followBegun();
        if (jobs.length) {
          resumeJobs(jobs);
          jobResumeTimer = setTimeout(() => {
            for (const runId of unresumedJobs()) followLiveReply(runId);
          }, 30_000);
        }
        if (start.unsaved) {
          localChanges++;
          marks.saved(start.unsaved);
          await flushWorkspace();
        } else await persist();
        // From here on this computer's app goes on with its chats by itself, all but those workflows
        // drive.
        startSaved = true;
        await restoreRelayConnection();
        followNotification();
        // Workflows read their store once the relay connection is known.
        workflows.start();
      } catch (e) {
        storageError = `Could not load your workspace. ${String(e)} No saved data has been overwritten.`;
      }
      void refreshModels();
      await refresh();
    })();
    return () => {
      disposed = true;
      workflows.stop();
      shutdown.stop();
      stopAccountUpdates();
      stopBackgroundWork();
      stopPeerReplies();
      stopBegunReplies();
      stopDeviceWork();
      stopPcReservations();
      stopUsageRefresh();
      limitThread.clear();
      stopNotificationView();
      stopNotifications();
      stopAppUpdates();
      stopCliUpdates();
      stopSignIns();
      stopBrowserSession();
      stopAnswers();
      stopRelayDrafts();
      stopAppSync();
      draftExchange.reset();
      window.removeEventListener('hashchange', notificationHash);
      navigator.serviceWorker?.removeEventListener('message', notificationMessage);
      cancelTouchMenu();
      window.removeEventListener('online', network);
      window.removeEventListener('offline', network);
      stopViewport();
      stopDrawerSwipe();
      clearTimeout(drawerSettleTimer);
      clearTimeout(focusTimer);
      clearInterval(loginPoll);
      clearInterval(usagePoll);
      clearTimeout(dayTimer);
      clearInterval(relayPoll);
      clearInterval(wslPoll);
      clearInterval(serverPoll);
      clearInterval(abandonPoll);
      clearInterval(continuePoll);
      clearTimeout(jobResumeTimer);
      clearTimeout(settleLater);
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('online', onReturn);
      document.removeEventListener('visibilitychange', onReturn);
      window.removeEventListener('blur', saveDraftsOnLeave);
      window.removeEventListener('pagehide', saveDraftsOnLeave);
      document.removeEventListener('visibilitychange', saveDraftsWhenHidden);
    };
  });
  // Whether the desktop app still answers this window: a banner while it does not, and a record
  // of the calls left waiting for its diagnostics (docs/standards/diagnostics.md). Each check-in
  // also tells the app how the window fares and the chat it shows, for the record of its last
  // minutes and a window built again (src-tauri/src/window_health.rs).
  /**
   * Takes in conversations and settings a sync brought: each replaces the window's copy in place,
   * light where the window holds its chats light, and the chats on screen and at work are given
   * their work. Deleted ones go, with their drafts. With `saved`, this computer's app saved them
   * already, its sync did (src-tauri/core/src/relay_sync.rs), and nothing is saved or published.
   */
  async function takeChats(
    upsert: Conversation[],
    remove: string[],
    meta?: Parameters<typeof applySharedMeta>[1],
    wholes?: Map<string, Conversation>,
    saved = false,
  ) {
    if (meta) applySharedMeta(workspace, meta);
    const gone = new Set(remove);
    const deleted = gone.size ? workspace.conversations.filter((c) => gone.has(c.id)) : [];
    if (gone.size) workspace.conversations = workspace.conversations.filter((c) => !gone.has(c.id));
    releaseDeleted(gone);
    // Where the window holds its chats light, a conversation a sync merged comes in
    // light, and the save that follows takes its work from the sync. One on screen,
    // one that holds its work now, one at work and one whose reply just ended, which
    // its alert reads, are given it.
    const shown = storeKeepsWork() ? shownChats() : undefined;
    const light: string[] = [];
    for (const incoming of upsert) {
      const existing = workspace.conversations.find((c) => c.id === incoming.id);
      if (bringsCompletion(existing, incoming)) monitored.completes(incoming.id);
      const keeps =
        !!shown &&
        (shown.has(incoming.id) ||
          (!!existing &&
            (chatsWithWork.has(incoming.id) ||
              existing.messages.at(-1)?.status !== incoming.messages.at(-1)?.status)));
      const entered = entering(incoming);
      // Preserve active object identities while network responses arrive.
      if (existing) replaceFields(existing, keepWork(entered, existing));
      else workspace.conversations.push(entered);
      const live = existing ?? workspace.conversations.at(-1)!;
      if (keeps || (shown && untrack(() => workBusy(live)))) holding(live, incoming);
      else if (shown) light.push(incoming.id);
    }
    dropDeleted(deleted);
    // The open chat's work as the relay recorded it, read with this sync.
    const whole = activeId ? wholes?.get(activeId) : undefined;
    if (whole) attachWork(whole);
    if (whole || upsert.some((c) => c.id === activeId)) followReceived();
    // A conversation deleted on another device takes its unsent draft along.
    const chats = new Set(workspace.conversations.map((c) => draftKey.chat(c.id)));
    for (const key of [...drafts.keys()])
      if (key.startsWith('chat:') && key !== composerDraftKey && !chats.has(key)) forgetDraft(key);
    // Received from the relay: only these conversations need saving here, and nothing
    // needs publishing back. Settings and the order travel with the index.
    noteFinishedChats();
    if (!loaded || (!upsert.length && !gone.size && !meta)) return;
    for (const conversation of upsert)
      if (saved) marks.adopted(conversation.id);
      else marks.received(conversation.id);
    // Those that came in light hold no work to let go of.
    for (const id of light) {
      chatsWithWork.delete(id);
      workTouched.delete(id);
    }
    // What this computer's app saved, its sync's, needs no saving here.
    if (!saved) {
      if (gone.size || meta) marks.local();
      await flushWorkspace();
    }
    refreshNewConnections();
  }
  // What this computer's app synced that this window has yet to take (`adoptSynced`): the chats
  // its sync saved, those it removed, and whether it changed the settings.
  const syncedChats = new Set<string>();
  const syncedGone = new Set<string>();
  let syncedMeta = false;
  /**
   * Takes in what this computer's app synced, in the queue of saves, so no save of this window's
   * runs meanwhile. A chat holding a change the window has not saved waits: that change goes to the
   * app with its next save, which the app merges with what its sync saved, and the window takes
   * the result after it.
   */
  function adoptSynced(chats: string[], removed: string[], meta: boolean): Promise<void> {
    for (const id of chats) syncedChats.add(id);
    for (const id of removed) {
      syncedGone.add(id);
      syncedChats.delete(id);
    }
    syncedMeta ||= meta;
    if (!syncedChats.size && !syncedGone.size && !syncedMeta) return Promise.resolve();
    const next = saveQueue.catch(() => {}).then(takeSynced);
    saveQueue = next;
    return next.catch(() => {});
  }
  async function takeSynced() {
    if (!loaded) return;
    const ready = [...syncedChats].filter((id) => !marks.unsavedChat(id));
    const gone = [...syncedGone].filter((id) => !marks.unsavedChat(id));
    const meta = syncedMeta && !marks.unsavedIndex();
    if (!ready.length && !gone.length && !meta) return;
    for (const id of ready) syncedChats.delete(id);
    for (const id of gone) syncedGone.delete(id);
    if (meta) syncedMeta = false;
    // Read whole where the window holds the chat whole: on screen, or at work.
    const shown = storeKeepsWork() ? shownChats() : undefined;
    const holdsWhole = (id: string) => {
      if (!shown) return true;
      const live = workspace.conversations.find((c) => c.id === id);
      return shown.has(id) || chatsWithWork.has(id) || (!!live && untrack(() => workBusy(live)));
    };
    const whole = ready.filter(holdsWhole);
    const light = [...ready.filter((id) => !holdsWhole(id)), ...gone];
    let read: Awaited<ReturnType<typeof readAdopted>>;
    try {
      read = await readAdopted(whole, light, meta);
    } catch {
      // Taken with the next poll's.
      for (const id of ready) syncedChats.add(id);
      for (const id of gone) syncedGone.add(id);
      syncedMeta ||= meta;
      return;
    }
    // A chat changed here while it was read waits for that change, which the app merges.
    const upsert: Conversation[] = [];
    const remove: string[] = [];
    for (const item of read.chats) {
      if (marks.unsavedChat(item.id)) {
        (item.chat ? syncedChats : syncedGone).add(item.id);
        continue;
      }
      noteAdopted(item.id, item.file);
      if (!item.chat) {
        if (workspace.conversations.some((c) => c.id === item.id)) remove.push(item.id);
        continue;
      }
      if (item.kept.length) keptWork.add(item.kept);
      upsert.push(withRecordedReplies(item.chat));
    }
    let settings = meta ? read.meta : undefined;
    if (settings && marks.unsavedIndex()) {
      syncedMeta = true;
      settings = undefined;
    } else if (settings) noteAdoptedMeta(read.read);
    // The next change of each goes whole, built on the copy taken.
    forgetChatCopies([...upsert.map((c) => c.id), ...remove]);
    await takeChats(upsert, remove, settings, undefined, true);
    followBegun();
  }
  /**
   * A chat the app's sync saved, with this window's copy of each reply the app records as it runs:
   * the window applied every event that reached it, which the copy saved may be some way behind,
   * and the reply goes as the app holds it whatever copy is taken (src-tauri/core/src/reply_record.rs).
   */
  function withRecordedReplies(chat: Conversation): Conversation {
    const recorded = recordingIn(chat.id);
    const live = recorded && workspace.conversations.find((c) => c.id === chat.id);
    if (!live) return chat;
    const messages = chat.messages.map((message) => {
      if (!recorded.has(message.id)) return message;
      const held = untrack(() => live.messages.find((m) => m.id === message.id));
      return held ? detached(held) : message;
    });
    return { ...chat, messages };
  }
  function watchAppAnswers() {
    if (!desktop()) return () => {};
    const earlier = takeRememberedStall();
    if (earlier) void recordWindowStall(earlier).catch(() => rememberStall(earlier));
    let stall: WindowStall | undefined;
    const health = watchWindowHealth();
    // Before the app builds this window again: its drafts and changes saved, and the chat named.
    const stopReloads = onWindowReloading(async () => {
      await saveDraftsNow().catch(() => {});
      await flushPending().catch(() => {});
      return activeId ?? undefined;
    });
    const answers = watchAnswers({
      check: (shown) => windowHeartbeat(shown, health.take(shown), activeId ?? undefined),
      stalled: (started, waitedMs) => {
        appNotAnswering = !!started;
        if (started) {
          stall = {
            noticedAt: Date.now(),
            unansweredMs: waitedMs,
            answeredAfterMs: null,
            calls: waitingCalls(),
          };
          rememberStall(stall);
        } else if (stall) {
          const answered = { ...stall, answeredAfterMs: waitedMs };
          stall = undefined;
          takeRememberedStall();
          void recordWindowStall(answered).catch(() => rememberStall(answered));
        }
      },
    });
    document.addEventListener('visibilitychange', answers.check);
    const stopFallbackWatch = watchIpcFallback(
      (fallback) => void recordIpcFallback(fallback).catch(() => {}),
    );
    return () => {
      answers.stop();
      health.stop();
      stopReloads();
      stopFallbackWatch();
      document.removeEventListener('visibilitychange', answers.check);
    };
  }
  let syncLeft = 0;
  /** Polls the relay. `now` publishes a change at once, after any poll already under way. */
  async function syncNow(now = false) {
    const version = relaySelectionVersion;
    try {
      const peers = await (now ? pollRelayNow() : pollRelay());
      if (peers) {
        followNotification();
        // The open chat's work, when reading it failed before.
        void showWork();
        presence = peers;
        presenceHeard = true;
        monitored.hear(peers, installation?.id);
        // An account signed in on another computer reads connected once that computer says so.
        if (pendingSignIns.size) noteSignIn();
        syncError = '';
        // A conversation whose images the relay lacks is named here while every other one syncs.
        syncNotice = relaySyncNotice();
        const left = relaySyncLeft();
        syncStatus = left
          ? `Syncing, ${left.toLocaleString()} ${left === 1 ? 'chat' : 'chats'} left`
          : `Synced ${new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' })}`;
        // What a poll left, as when a computer syncs for the first time, the next takes up at once
        // while there is less of it each time.
        if (left && (!syncLeft || left < syncLeft)) setTimeout(() => paired && void syncNow());
        syncLeft = left;
      }
    } catch (e) {
      if (version !== relaySelectionVersion) return;
      syncError = String(e);
      presence = presence.map((p) => ({ ...p, online: false }));
      monitored.unheard();
    }
  }
  async function pair(url: string, key: string) {
    ++relaySelectionVersion;
    await persist();
    try {
      await connectRelay(url, key);
    } catch (error) {
      syncError = String(error).replace(/^Error: /, '');
      if (error instanceof BrowserWorkspaceStorageError) {
        loaded = false;
        paired = false;
        relayRestorePending = false;
        storageError = error.message;
      }
      throw error;
    }
    paired = true;
    relayRestorePending = false;
    await syncNow();
    if (!desktop() && paired) {
      view = 'chat';
      notificationTarget = notificationConversation(window.location.hash);
      followNotification();
    }
    if (!active && !draftComputerId) draftComputerId = computers[0]?.id ?? '';
  }
  async function unpair() {
    ++relaySelectionVersion;
    await disconnectRelay();
    paired = false;
    relayRestorePending = false;
    presence = [];
    presenceHeard = false;
    monitored.forget();
    syncError = '';
    syncNotice = '';
    syncStatus = '';
  }
  // Changes to be synchronized, so relay polls can skip the whole-workspace sync while nothing
  // changed. Streamed reply events count too, because they update messages before a save.
  let localChanges = 0;
  // Copies of conversations for syncing and saving. Each shares with the one before it every
  // message and call that did not change, so a reply running in a long chat costs a poll and a
  // save what it changed, not the whole chat (src/lib/chat-snapshots.ts). Tests check each copy
  // against a full parse.
  const verifyingCopies = !!(globalThis as { studioVerifySnapshots?: boolean })
    .studioVerifySnapshots;
  const snapshots = createChatSnapshots({ verify: verifyingCopies });
  // What changed here since the last save and the last sync: named conversations, the replicated
  // settings, or everything when a change names nothing (src/lib/change-marks.ts). A change that
  // names its message, as each event of a running reply does, leaves the other messages' copies
  // as they are.
  const marks = createChangeMarks((chatId, messageId) => {
    if (chatId === undefined) {
      snapshots.touchAll();
      limitChats = undefined;
    } else {
      snapshots.touch(chatId, messageId);
      limitChats?.add(chatId);
    }
    // A chat that changed or arrived may hold work here, which it leaves to its file once saved.
    if (storeKeepsWork()) {
      if (chatId === undefined)
        for (const conversation of workspace.conversations) chatsWithWork.add(conversation.id);
      else {
        chatsWithWork.add(chatId);
        workTouched.set(chatId, Date.now());
      }
    }
    // Tests read a copy after every change, so an edit the copies would miss shows at the next.
    if (verifyingCopies && chatId !== undefined)
      queueMicrotask(() => {
        const conversation = workspace.conversations.find((c) => c.id === chatId);
        if (!conversation) return;
        try {
          chatCopy(conversation);
        } catch {
          // Logged by `chatCopy`.
        }
      });
  });
  /** A detached, validated copy of a conversation this device holds, as it syncs and saves it. */
  function chatCopy(conversation: Conversation): Conversation {
    try {
      return snapshots.read(conversation);
    } catch (error) {
      if (verifyingCopies) console.error('[chat-snapshots]', String(error));
      throw error;
    }
  }
  /** Whether this window runs a reply on the given connection itself, rather than a relay job. */
  function runsHere(connectionId?: string) {
    if (!desktop()) return false;
    if (!connectionId) return true;
    const connection = workspace.fleet.connections.find((c) => c.id === connectionId);
    return (
      !!connection && executionHost(workspace.fleet, connection.environmentId) === installation?.id
    );
  }
  /** Checks any connection this device owns whose status is not known yet. */
  function refreshNewConnections() {
    if (
      workspace.fleet.connections.some(
        (c) =>
          executionHost(workspace.fleet, c.environmentId) === installation?.id &&
          !connectionStatuses[c.id],
      )
    )
      void refreshConnections();
  }
  /**
   * Copies of these conversations for the desktop app to save as bytes. A save must never fail
   * over a conversation the schema refuses, so without a copy of each they are saved as they are.
   */
  function savedCopies(conversations: Conversation[]): Conversation[] | undefined {
    if (!desktop()) return;
    try {
      return conversations.map(chatCopy);
    } catch {
      return;
    }
  }
  /**
   * A copy of a conversation for a save that sends every one of them. Like `savedCopies`, it
   * never fails: a conversation the schema refuses is copied as it is.
   */
  function savedCopy(conversation: Conversation): Conversation {
    try {
      return chatCopy(conversation);
    } catch {
      return detached(conversation);
    }
  }
  async function flushWorkspace() {
    if (!loaded) return;
    estimateLimitUseSoon();
    const scope = workspaceStorageScope();
    // Saving serializes the workspace anyway, so copying it first only walked every
    // conversation twice. The queued save keeps this workspace and writes its newest state,
    // which is what the file should hold; a later reassignment cannot redirect it.
    const saved = workspace;
    // What it takes stays unsaved until it is written, so that what the app synced, which the window
    // may be reading as this waits behind it, takes nothing's place that this save has yet to write.
    const { chats: pending, written } = marks.takeForSave();
    const next = saveQueue.catch(() => {}).then(async () => {
      const started = performance.now();
      lastSavedAt = Date.now();
      try {
        // Resolve the named conversations when the save runs, so it sends their newest state.
        const changed = pending && saved.conversations.filter((c) => pending.has(c.id));
        lastSaveBytes = await saveWorkspace(
          saved,
          scope,
          changed,
          changed && savedCopies(changed),
          savedCopy,
        );
      } finally {
        lastSaveMs = performance.now() - started;
      }
    });
    saveQueue = next;
    savesUnderWay++;
    // A save the app leaves unanswered says so, while replies and the page carry on.
    const unanswered = setTimeout(() => {
      if (!storageError) storageError = 'Changes are not being saved.';
    }, saveWarning);
    try {
      await next;
      storageError = '';
    } catch (e) {
      // A failed save must never leave its conversations looking saved.
      marks.failedSave();
      storageError = `Changes could not be saved: ${String(e)}`;
      throw e;
    } finally {
      written();
      clearTimeout(unanswered);
      savesUnderWay--;
    }
    // The files now hold every chat as it is here, but for what changed meanwhile.
    if (!savesUnderWay) settleWork();
    if (syncedChats.size || syncedGone.size || syncedMeta) void adoptSynced([], [], false);
  }
  const saveWarning = 30_000;
  // A reply waits this long for its message to be saved, then starts anyway: a save the app never
  // answers held every new reply at Responding for an hour on 2026-10-08.
  const replySaveWait = 10_000;
  function within<T>(work: Promise<T>, ms: number): Promise<T | void> {
    return Promise.race([work, new Promise<void>((resolve) => setTimeout(resolve, ms))]);
  }
  /**
   * Saves and publishes every conversation and setting: for changes nobody named. `local = false`
   * stores what arrived from the relay without publishing it back.
   */
  async function persist(local = true) {
    if (!loaded) return;
    if (local) {
      localChanges++;
      marks.chat();
    } else marks.received();
    await flushWorkspace();
  }
  /** Saves and publishes a change to one conversation, leaving the rest as it is saved. */
  async function persistChat(chatId: string) {
    if (!loaded) return;
    localChanges++;
    marks.chat(chatId);
    await flushWorkspace();
  }
  /** Saves and publishes the replicated settings: computers, accounts, templates, instructions. */
  async function persistSettings() {
    if (!loaded) return;
    localChanges++;
    marks.meta();
    await flushWorkspace();
  }
  /** Saves what this device keeps to itself, such as remembered choices, publishing nothing. */
  async function persistLocal() {
    if (!loaded) return;
    marks.local();
    await flushWorkspace();
  }
  /** Writes whatever is still unsaved, and waits for saves already queued. */
  async function flushPending() {
    if (marks.unsaved()) await flushWorkspace();
    else await saveQueue.catch(() => {});
  }
  // When the last save began, how long it took, and how many bytes of conversations it wrote: all
  // of each one that changed, 7 MB for the six chats replying on 2026-12-07. What replies stream is
  // saved again only once that is a small share of the time and, on average, half a megabyte a
  // second, every reply's with it; a reply's own end, its plans, questions and file changes still
  // save at once.
  let lastSavedAt = 0;
  let lastSaveMs = 0;
  let lastSaveBytes = 0;
  const streamSaveDue = () =>
    Date.now() - lastSavedAt >=
    Math.min(15_000, Math.max(1_000, lastSaveMs * 50, lastSaveBytes / 512));
  // A streamed reply asks to save far faster than a large workspace can be written. Each save
  // writes the newest state, so requests made while one runs only need one more save after it.
  let savingSoon = false;
  let saveAgain = false;
  /**
   * Saves and publishes a change to one conversation soon, or every one when none is named.
   * `messageId` names the only message of it that changed.
   */
  function saveSoon(chatId?: string, messageId?: string) {
    marks.chat(chatId, messageId);
    scheduleSave();
  }
  /** Saves and publishes a change to the replicated settings soon. */
  function saveSettingsSoon() {
    marks.meta();
    scheduleSave();
  }
  /** Saves remembered choices and other state this device keeps to itself soon. */
  function saveLocalSoon() {
    marks.local();
    scheduleSave();
  }
  function scheduleSave() {
    saveAgain = true;
    if (savingSoon) return;
    void (async () => {
      savingSoon = true;
      try {
        while (saveAgain) {
          saveAgain = false;
          localChanges++;
          await flushWorkspace().catch(() => {});
        }
      } finally {
        savingSoon = false;
      }
    })();
  }
  async function restartToUpdate() {
    // Finish saving this workspace and its drafts before the installer closes the app.
    await saveDraftsNow();
    await persist();
    await installAppUpdate();
  }
  async function restartFromSidebar() {
    if (restartingForUpdate) return;
    restartingForUpdate = true;
    try {
      await restartToUpdate();
    } catch (e) {
      notice = String(e);
    } finally {
      restartingForUpdate = false;
    }
  }
  /**
   * Shut down when chats finish (src/lib/shutdown-watch.ts): the work this computer has left. Its
   * replies, those this window is starting here and those it runs for other devices, the messages
   * queued behind a running reply that it sends, the chats it goes on with after a usage limit, and
   * the workflow runs it drives.
   */
  function shutdownWork(running: readonly string[]): Waiting {
    const starting = Object.entries(runs).flatMap(([id, runId]) => {
      const conversation = workspace.conversations.find((c) => c.id === id);
      const reply = conversation?.messages.findLast((m) => m.runId === runId);
      return runsHere(reply?.settings?.connectionId ?? conversation?.settings.connectionId)
        ? [id]
        : [];
    });
    const chats = unfinishedChats(workspace.conversations, {
      running: [...running, ...starting, ...chatsRunningForOthers()],
      queued: queuedHere(),
      replying: conversationRunning,
      // A chat whose account cannot answer, such as one signed out, never goes on by itself.
      continuesHere: (c) => drivesContinue(c) && readyToSend(c),
      now: Date.now(),
    });
    return { chats: chats.size, workflows: workflows.drivenRuns() };
  }
  /** What the computer keeps before it turns off: drafts and chats, published as they stand. */
  async function beforeShutdown() {
    await saveDraftsNow();
    await flushWorkspace();
    if (paired) await within(syncNow(true), 15_000);
  }
  const shutdown = new ShutdownWatch(shutdownWork, beforeShutdown, (message) => (notice = message));
  const shutdownTitle = $derived.by(() => {
    const waiting = shutdown.state.phase === 'watching' ? waitingText(shutdown.waiting) : '';
    return waiting ? `Shut down when chats finish · ${waiting}` : 'Shut down when chats finish';
  });
  function toggleShutdown() {
    void shutdown.toggle().catch((e) => (notice = String(e).replace(/^Error: /, '')));
  }
  // A watch left on before the window reloaded goes on once the chats are read.
  $effect(() => {
    if (loaded && desktop() && !installation?.server) untrack(() => void shutdown.start());
  });
  // This computer's CPU, memory and GPU at the foot of the sidebar, Agent Studio's part of each
  // apart (src/lib/resource-watch.svelte.ts), read while the window shows, in the style Settings →
  // Appearance chooses, and not at all when it chooses Off; a server host's window is never seen.
  const resources = new ResourceWatch();
  let resourcesOpen = $state(false);
  const resourceStyle = $derived(appearance.settings.resourceMeters);
  $effect(() => {
    if (loaded && desktop() && installation && !installation.server && resourceStyle !== 'off')
      return untrack(() => resources.start());
  });
  function openRewind(messageId?: string) {
    if (
      !active?.messages.some((m) => m.role === 'user' && !m.fromChat && !m.fromWork && !m.senders)
    ) {
      historyError = 'There are no messages to rewind.';
      return;
    }
    if (activeRunning || historyBusy || activeWaiting.length) {
      historyError = 'Wait for the response and queued messages to finish before rewinding.';
      return;
    }
    historyError = '';
    // A clicked message is the one to return to, so it rewinds at once: Undo rewind takes it
    // back. /rewind asks which message.
    if (messageId) {
      const id = active.id;
      void changeHistory(messageId).catch((e) => {
        if (activeId === id) historyError = String(e);
      });
      return;
    }
    historyAction = {
      kind: 'rewind',
      conversationId: active.id,
      session: workspaceSession,
    };
  }
  function openUndoFiles(runId?: string) {
    if (!active || activeRunning || historyBusy || activeWaiting.length) {
      historyError = 'Open an idle conversation before Undo.';
      return;
    }
    const target =
      runId ??
      active.messages.findLast(
        (m) => m.role === 'assistant' && m.fileChanges?.edits.length && !allUndone(m),
      )?.runId;
    if (!target) {
      historyError = 'There are no recorded file edits to undo.';
      return;
    }
    historyError = '';
    historyAction = {
      kind: 'files',
      conversationId: active.id,
      runId: target,
      session: workspaceSession,
    };
  }
  // What a rewind in this window put in a conversation's composer and what it replaced there,
  // so Undo rewind can take back a returned message left as it was.
  const rewoundDrafts = new Map<
    string,
    { rewind: string; before: DraftContent; after: DraftContent }
  >();
  // Chats whose next reply follows a rewind, which its request says (`rewound`).
  const rewoundSends = new Set<string>();
  /** Any submission, including a retry, ends the chance to undo a rewind. */
  function endRewind(conversation: Conversation) {
    if (conversation.rewind) rewoundSends.add(conversation.id);
    delete conversation.rewind;
    rewoundDrafts.delete(conversation.id);
  }
  // A conversation's composer content, whether it is open or kept for its return.
  function draftOf(id: string): DraftContent {
    const key = draftKey.chat(id);
    return (
      (key === composerDraftKey ? composerContent() : drafts.get(key)) ?? {
        text: '',
        images: [],
        mentions: [],
        staleMentions: [],
        mentionScope: '',
      }
    );
  }
  function setDraftOf(id: string, content: DraftContent) {
    const key = draftKey.chat(id);
    if (key === composerDraftKey) applyComposer(content);
    else if (hasDraft(content)) putDraft(key, content);
    else forgetDraft(key);
  }
  // A rewound message returns to its open composer ahead of the draft, replacing one an earlier
  // rewind returned there that is still as it was. The function given back undoes this, for a
  // rewind that could not be saved.
  function returnToComposer(
    before: Conversation,
    next: Conversation,
    returning: Awaited<ReturnType<typeof rewoundMessage>>,
  ) {
    const draft = draftOf(next.id),
      earlier = rewoundDrafts.get(next.id);
    const base =
      earlier && earlier.rewind === before.rewind?.createdAt && sameReturned(draft, earlier.after)
        ? earlier.before
        : draft;
    const restored = returnedDraft(base, returning.message, {
      connectionId: selectedSettings.connectionId,
      mentionScope: mentionSelection,
    });
    setDraftOf(next.id, restored.draft);
    rewoundDrafts.set(next.id, {
      rewind: next.rewind!.createdAt,
      before: base,
      after: restored.draft,
    });
    const { unread } = returning;
    attachmentError = unread
      ? `${unread} image${unread === 1 ? '' : 's'} of the rewound message could not be read. Undo rewind restores the message with ${unread === 1 ? 'it' : 'them'}.`
      : '';
    return () => {
      if (sameReturned(draftOf(next.id), restored.draft)) setDraftOf(next.id, draft);
      if (earlier) rewoundDrafts.set(next.id, earlier);
      else rewoundDrafts.delete(next.id);
    };
  }
  // Undo rewind takes the returned message back out of the composer while it is as the rewind
  // left it. The function given back returns it again, for an undo that could not be saved.
  function takeBackReturned(before: Conversation) {
    const placed = rewoundDrafts.get(before.id);
    rewoundDrafts.delete(before.id);
    const taken =
      !!placed &&
      placed.rewind === before.rewind?.createdAt &&
      sameReturned(draftOf(before.id), placed.after);
    if (placed && taken) {
      setDraftOf(before.id, placed.before);
      attachmentError = '';
    }
    return () => {
      if (!placed) return;
      if (taken && sameReturned(draftOf(before.id), placed.before))
        setDraftOf(before.id, placed.after);
      rewoundDrafts.set(before.id, placed);
    };
  }
  async function changeHistory(messageId?: string) {
    if (!active || activeRunning || historyBusy || activeWaiting.length)
      throw new Error('Wait for the response to finish before rewinding.');
    const id = active.id,
      session = workspaceSession;
    let before: Conversation | undefined,
      restoreComposer = () => {};
    historyBusy = true;
    try {
      // A rewound message returns to the composer, its images read back into memory first.
      const returning = messageId
        ? await rewoundMessage(active, messageId, readChatImage)
        : undefined;
      if (session !== workspaceSession || active?.id !== id) return;
      before = detached(active);
      const next = messageId ? rewindConversation(before, messageId) : undoRewind(before);
      workspace.conversations = workspace.conversations.map((c) => (c.id === next.id ? next : c));
      // Nothing that comes back with that is new.
      shownLast = undefined;
      restoreComposer = returning
        ? returnToComposer(before, next, returning)
        : takeBackReturned(before);
      await persistChat(next.id);
      if (session !== workspaceSession) return;
      await releaseConversation(next.id, next.settings.connectionId).catch(() => {});
      historyError = '';
      // The conversation now ends elsewhere: drop held space and show the new end.
      virtualSpace?.clear();
      nearBottom = true;
      void scrollToEnd();
      // The control that started this is usually gone; continue in the composer.
      void tick().then(() =>
        requestAnimationFrame(() => {
          if (!historyAction && session === workspaceSession)
            composerInput?.focus({ preventScroll: true });
        }),
      );
    } catch (e) {
      if (session === workspaceSession && before) {
        const saved = before;
        workspace.conversations = workspace.conversations.map((c) =>
          c.id === saved.id ? saved : c,
        );
        restoreComposer();
      }
      throw e;
    } finally {
      if (session === workspaceSession) historyBusy = false;
    }
  }
  async function prepareUndo(conversationId: string, session: number) {
    if (
      session !== workspaceSession ||
      !active ||
      active.id !== conversationId ||
      activeRunning
    )
      throw new Error('The conversation changed. Reopen Undo.');
    // Undo reads this conversation from the saved file, so it must be there as shown.
    await persistChat(conversationId);
  }
  async function markFilesUndone(conversationId: string, marks: UndoneMark[], session: number) {
    if (session !== workspaceSession) return;
    const conversation = workspace.conversations.find((c) => c.id === conversationId);
    if (!conversation) return;
    let marked = false;
    for (const mark of marks) {
      const message = conversation.messages.find((m) => m.runId === mark.runId);
      if (message) marked = markUndone(message, mark) || marked;
    }
    if (marked) conversation.historyRevision = (conversation.historyRevision ?? 0) + 1;
    conversation.updatedAt = new Date().toISOString();
    await persistChat(conversation.id);
  }
  async function updateInputTemplate(
    template: InputTemplate | undefined,
    previous?: InputTemplate,
  ) {
    const session = workspaceSession;
    const before = $state.snapshot(workspace.inputTemplates);
    const current = before?.find((item) => item.id === (previous?.id ?? template?.id));
    if (JSON.stringify(current) !== JSON.stringify(previous))
      throw new Error(
        'This template changed on another device. Reopen it from the library before editing.',
      );
    const next = inputTemplatesSchema.parse(
      template
        ? previous
          ? (before ?? []).map((item) => (item.id === template.id ? template : item))
          : [...(before ?? []), template]
        : (before ?? []).filter((item) => item.id !== previous?.id),
    );
    workspace.inputTemplates = next;
    try {
      await persistSettings();
    } catch {
      if (
        session === workspaceSession &&
        JSON.stringify(workspace.inputTemplates) === JSON.stringify(next)
      )
        workspace.inputTemplates = before;
      throw new Error('The template could not be saved. Your changes are still here; try again.');
    }
  }
  async function saveClaudeInstructions(value: string | undefined, previous: string | undefined) {
    const session = workspaceSession;
    const before = workspace.claudeInstructions;
    if (before !== previous)
      throw new Error(
        'These instructions changed on another device. Save again to replace them with your text.',
      );
    workspace.claudeInstructions = value;
    try {
      await persistSettings();
    } catch {
      if (session === workspaceSession && workspace.claudeInstructions === value)
        workspace.claudeInstructions = before;
      throw new Error('The instructions could not be saved. Your text is still here; try again.');
    }
  }
  async function saveCodexInstructions(value: string | undefined, previous: string | undefined) {
    const session = workspaceSession;
    const before = workspace.codexInstructions;
    if (before !== previous)
      throw new Error(
        'These instructions changed on another device. Save again to replace them with your text.',
      );
    if (value === undefined) delete workspace.codexInstructions;
    else workspace.codexInstructions = value;
    try {
      await persistSettings();
    } catch {
      if (session === workspaceSession && workspace.codexInstructions === value) {
        if (before === undefined) delete workspace.codexInstructions;
        else workspace.codexInstructions = before;
      }
      throw new Error('The instructions could not be saved. Your text is still here; try again.');
    }
  }
  /**
   * Sets the auto-compaction size new chats of `agent` start with, on every device of the
   * workspace (src/lib/auto-compact-defaults.ts). Chats that exist keep theirs; new chats not sent
   * yet that still had the old size take the new one.
   */
  async function saveAutoCompactDefault(agent: AutoCompactAgent, tokens: number | undefined) {
    if (!loaded) throw new Error('The workspace is still loading.');
    const session = workspaceSession;
    const before = workspace.autoCompactDefaults;
    const previous = before?.[agent];
    if (previous === tokens) return;
    workspace.autoCompactDefaults = withAutoCompactDefault(before, agent, tokens);
    try {
      await persistSettings();
    } catch {
      if (session === workspaceSession) workspace.autoCompactDefaults = before;
      throw new Error('The setting could not be saved.');
    }
    if (session !== workspaceSession) return;
    const follows = (settings?: ChatSettings): settings is ChatSettings =>
      settings?.provider === agent && settings.autoCompactTokens === previous;
    const following = (settings: ChatSettings) =>
      withStartingSize(settings, workspace.autoCompactDefaults);
    if (!activeId && follows(draftSettings)) draftSettings = following(draftSettings);
    for (const scratch of scratches) {
      // The open one follows its draft's settings.
      if (!activeId && scratch.id === scratchId) continue;
      const settings = $state.snapshot(scratch.settings);
      if (!follows(settings)) continue;
      placeScratch(scratch.id, {
        computerId: scratch.computerId,
        location: $state.snapshot(scratch.location),
        settings: following(settings),
        branch: scratch.branch,
        lastBranch: $state.snapshot(scratch.lastBranch),
        worktree: scratch.worktree,
      });
    }
  }
  function closeTemplates() {
    templatesOpen = false;
    void tick().then(() => composerInput?.focus());
  }
  async function refresh(forceUsage = false) {
    if (refreshing) return;
    refreshing = true;
    try {
      await refreshWsl();
      await refreshCliInventories();
      statuses = await detectProviders();
      if (installation)
        environmentLogins[installation.id] = Object.fromEntries(statuses.map((s) => [s.id, s]));
      // Connected accounts report their own login identities first, so a terminal login of an
      // account connected elsewhere on this computer joins that account's label, not a new one.
      await refreshConnections();
      const before = workspace.fleet.connections.length;
      const detected = (environmentId: string) => {
        const inventory = cliInventories[environmentId];
        return inventory?.error || !inventory?.entries
          ? undefined
          : inventory.entries.filter((entry) => entry.path).map((entry) => entry.id);
      };
      const own = workspace.fleet.environments.filter(
        (e) => executionHost(workspace.fleet, e.id) === installation?.id,
      );
      // This computer's own logins first, saved and checked (an account's check reads its saved
      // connection) before its WSL distributions take its accounts.
      for (const environment of own.filter((e) => !e.discoveredOn)) {
        const providers = detected(environment.id);
        if (providers)
          ensureEnvironmentConnections(
            workspace.fleet,
            environment.id,
            providers,
            loginIdentities(),
          );
      }
      if (workspace.fleet.connections.length !== before) {
        await persistSettings();
        await refreshConnections(undefined, true);
      }
      const added = workspace.fleet.connections.length;
      let distributions = false;
      for (const environment of own.filter((e) => e.discoveredOn)) {
        const providers = detected(environment.id);
        if (!providers) continue;
        await probeEnvironmentLogins(environment.id, providers);
        distributions = addDistributionAccounts(environment.id, providers) || distributions;
        ensureEnvironmentConnections(workspace.fleet, environment.id, providers, loginIdentities());
      }
      if (workspace.fleet.connections.length !== added) {
        await persistSettings();
        await refreshConnections(undefined, true);
      } else if (distributions) await persistLocal();
      if (view === 'connections') void refreshAccountUsage(forceUsage);
      noteSignIn();
    } catch (e) {
      notice = String(e);
    } finally {
      refreshing = false;
    }
  }
  // Sign-in finishes in the browser or a terminal, whatever replies run meanwhile, so each
  // account signed in to here is followed by checking that account alone until it reports
  // ready. A provider's own login is followed by refreshing everything.
  async function checkSignIn() {
    const now = Date.now();
    const accounts: Connection[] = [];
    let everything = false;
    for (const [key, pending] of pendingSignIns) {
      if (pending.until <= now) {
        pendingSignIns.delete(key);
        continue;
      }
      const connection = workspace.fleet.connections.find((c) => c.id === pending.connectionId);
      if (
        connection &&
        executionHost(workspace.fleet, connection.environmentId) === installation?.id
      )
        accounts.push(connection);
      // Another computer checks its own accounts and reports them with its heartbeat.
      else if (!connection) everything = true;
    }
    if (everything) await refresh();
    await Promise.all(
      accounts.map(async (connection) => {
        await connectionChecks.get(connection.id);
        await checkConnection(connection);
      }),
    );
    noteSignIn();
  }
  // An account's status as this computer checked it, or as its own computer reports it.
  function reportedStatus(connectionId: string) {
    const connection = workspace.fleet.connections.find((c) => c.id === connectionId);
    const host = connection && executionHost(workspace.fleet, connection.environmentId);
    if (!connection || host === installation?.id) return connectionStatuses[connectionId];
    return presence
      .find((p) => p.environmentId === host && p.online)
      ?.connections.find((c) => c.connectionId === connectionId);
  }
  function noteSignIn() {
    for (const [key, pending] of pendingSignIns) {
      const status = pending.connectionId
        ? reportedStatus(pending.connectionId)
        : statuses.find((s) => s.id === pending.provider);
      if (status?.auth !== 'ready') continue;
      pendingSignIns.delete(key);
      endSignInPrompt(key);
    }
  }
  function endSignInPrompt(key: string) {
    if (signInPrompt?.key !== key) return;
    if (notice === signInPrompt.text) notice = '';
    signInPrompt = undefined;
  }
  async function refreshWsl() {
    if (installation?.platform !== 'windows' || wslRefreshing) return;
    wslRefreshing = true;
    try {
      const discovery = await discoverWsl();
      wslDiscovery = discovery;
      wslError = discovery.warning ?? '';
      const before = JSON.stringify(workspace.fleet);
      registerWslEnvironments(workspace.fleet, installation, discovery);
      if (JSON.stringify(workspace.fleet) !== before) await persistSettings();
    } catch (e) {
      wslError = String(e);
    } finally {
      wslRefreshing = false;
    }
  }
  async function refreshConnections(location?: ChatLocation, missingOnly = false) {
    if (!desktop() || !installation) return;
    await Promise.all(
      workspace.fleet.connections
        .filter(
          (c) =>
            executionHost(workspace.fleet, c.environmentId) === installation?.id &&
            (!location || c.environmentId === locationExecutionId(location)) &&
            (!missingOnly || !connectionStatuses[c.id]),
        )
        .map(checkConnection),
    );
  }
  function checkConnection(c: Connection) {
    const pending = connectionChecks.get(c.id);
    if (pending) return pending;
    const account = workspace.fleet.accounts.find((a) => a.id === c.accountId);
    if (!account) return;
    connectionCheckedAt.set(c.id, Date.now());
    const check = detectConnection(account.provider, c.id)
      .then((status) => {
        connectionStatuses[c.id] = status;
      })
      .catch((e) => {
        connectionStatuses[c.id] = {
          id: account.provider,
          installed: false,
          auth: 'unknown',
          version: null,
          detail: String(e),
          checkFailed: true,
        };
      })
      .finally(() => {
        connectionChecks.delete(c.id);
      });
    connectionChecks.set(c.id, check);
    return check;
  }
  // A Claude or Codex login can lapse between refreshes, which wait for replies running here:
  // the CLI finds out when a reply or a usage reading next tries to renew it, and reports the
  // account signed out from then on. These checks of named accounts on this computer run
  // whatever replies do, at most every ten seconds each unless `force`d after such a failure.
  async function recheckConnections(ids: string[], force = false) {
    if (!desktop() || !installation) return;
    const now = Date.now();
    await Promise.all(
      workspace.fleet.connections
        .filter(
          (c) =>
            ids.includes(c.id) &&
            executionHost(workspace.fleet, c.environmentId) === installation?.id &&
            workspace.fleet.accounts.some(
              (a) => a.id === c.accountId && (a.provider === 'claude' || a.provider === 'codex'),
            ) &&
            (force || now - (connectionCheckedAt.get(c.id) ?? 0) >= 10_000),
        )
        .map(async (c) => {
          // A check already under way may have read the login before the renewal failed.
          if (force) await connectionChecks.get(c.id);
          await checkConnection(c);
        }),
    );
  }
  // Managed WSL distributions have no provider-level status; check their existing logins only
  // while no account of that agent is connected there, the only time detection adds one.
  async function probeEnvironmentLogins(environmentId: string, detected: ProviderId[]) {
    const missing = detected.filter(
      (provider) => !environmentOffers(workspace.fleet, environmentId, provider),
    );
    await Promise.all(
      missing.map(async (provider) => {
        let status: ProviderStatus;
        try {
          status = await detectEnvironmentLogin(environmentId, provider);
        } catch (e) {
          status = {
            id: provider,
            installed: false,
            auth: 'unknown',
            version: null,
            detail: String(e),
          };
        }
        environmentLogins[environmentId] = {
          ...environmentLogins[environmentId],
          [provider]: status,
        };
      }),
    );
  }
  // This computer's accounts join each WSL distribution it manages by themselves, once each, so
  // one removed there stays removed. Returns whether the accounts it remembers changed.
  function addDistributionAccounts(environmentId: string, detected: ProviderId[]) {
    const remembered = workspace.preferences.distributionAccounts?.[environmentId] ?? [];
    const known = new Set(remembered);
    for (const provider of detected)
      addHostAccounts(
        workspace.fleet,
        environmentId,
        provider,
        known,
        (id) => connectionStatus(id)?.auth === 'ready',
        loginIdentities(),
      );
    const { accounts: labels, connections } = workspace.fleet;
    const accounts = [...known].filter((id) =>
      [...labels, ...connections].some((entry) => entry.id === id),
    );
    if (accounts.length === remembered.length && accounts.every((id, i) => id === remembered[i]))
      return false;
    workspace.preferences.distributionAccounts = {
      ...workspace.preferences.distributionAccounts,
      [environmentId]: accounts,
    };
    return true;
  }
  function loginIdentities(): LoginIdentities {
    return {
      login: (environmentId, provider) =>
        loginIdentity(environmentLogins[environmentId]?.[provider]),
      connection: (id) => loginIdentity(connectionStatus(id)),
    };
  }
  async function refreshCliInventories() {
    if (!desktop() || !installation) return;
    await Promise.all(
      workspace.fleet.environments
        .filter((e) => executionHost(workspace.fleet, e.id) === installation?.id)
        .map(async (environment) => {
          cliInventories[environment.id] = { ...cliInventories[environment.id], checking: true };
          try {
            const entries = await inspectEnvironmentClis(environment.id);
            cliInventories[environment.id] = { entries, checking: false };
          } catch (e) {
            cliInventories[environment.id] = {
              ...cliInventories[environment.id],
              checking: false,
              error: String(e),
            };
          }
        }),
    );
  }
  function statusFor(id: ProviderId) {
    return statuses.find((s) => s.id === id);
  }
  function environmentOnline(environmentId: string) {
    const host = executionHost(workspace.fleet, environmentId);
    if (desktop() && host === installation?.id) return true;
    return (
      paired && !syncError && online && presence.some((p) => p.environmentId === host && p.online)
    );
  }
  function computerOnline(computerId: string) {
    return (
      computers
        .find((c) => c.id === computerId)
        ?.environments.some((e) => environmentOnline(e.id)) ?? false
    );
  }
  function canQueryConnection(connectionId?: string, provider = selectedSettings.provider) {
    if (!connectionId) return desktop() && statusFor(provider)?.auth === 'ready';
    const connection = workspace.fleet.connections.find((c) => c.id === connectionId);
    if (!connection) return false;
    const status = connectionStatus(connectionId);
    return (
      environmentOnline(connection.environmentId) && !!status?.installed && status.auth === 'ready'
    );
  }
  function connectionStatus(id: string) {
    const connection = workspace.fleet.connections.find((c) => c.id === id);
    if (!connection) return undefined;
    const host = executionHost(workspace.fleet, connection.environmentId);
    return host === installation?.id
      ? connectionStatuses[id]
      : presence
          .find((p) => p.environmentId === host && p.online)
          ?.connections.find((c) => c.connectionId === id);
  }
  // The CLI reports this account signed out, as it also does once a reply or a usage reading
  // could not renew an expired login.
  function needsSignIn(id: string | undefined) {
    const status = id ? connectionStatus(id) : undefined;
    return !!status?.installed && status.auth === 'login';
  }
  function canChooseConnection(id: string) {
    const status = connectionStatus(id);
    if (status) return status.installed;
    const connection = workspace.fleet.connections.find((c) => c.id === id);
    // Local choices can be prepared while detection runs; sending still requires a ready result.
    return (
      !!connection &&
      desktop() &&
      executionHost(workspace.fleet, connection.environmentId) === installation?.id
    );
  }
  function modelScopeKey(settings: Pick<ChatSettings, 'provider' | 'connectionId'>) {
    const connection = workspace.fleet.connections.find((c) => c.id === settings.connectionId);
    return JSON.stringify([settings.provider, connection ?? settings.connectionId ?? null]);
  }
  const modelRefreshWarning = 'Could not refresh models.';
  function applyCliUpdates(next: CliUpdates) {
    const updated = newlyUpdated(cliUpdates, next);
    cliUpdates = next;
    if (!updated.length) return;
    forgetCatalogs(updated);
    // A check made while the update replaced the CLI may have found none there, which keeps
    // its accounts from signing in until they are checked again.
    void recheckConnections(
      workspace.fleet.connections
        .filter((c) =>
          updated.some(
            (update) =>
              update.environmentId === c.environmentId &&
              workspace.fleet.accounts.some(
                (a) => a.id === c.accountId && a.provider === update.provider,
              ),
          ),
        )
        .map((c) => c.id),
      true,
    );
  }
  // An updated CLI can offer newer models (Claude Code also resolves its aliases anew), so the
  // catalogs of that CLI in that environment are stale.
  function forgetCatalogs(updated: { provider: string; environmentId: string }[]) {
    for (const key of [...modelCache.keys()]) {
      const [provider, connection] = JSON.parse(key) as [string, unknown];
      const environmentId = (connection as { environmentId?: unknown } | null)?.environmentId;
      if (
        updated.some(
          (update) =>
            update.provider === provider &&
            (typeof environmentId !== 'string' || update.environmentId === environmentId),
        )
      )
        modelCache.delete(key);
    }
    if (updated.some((update) => update.provider === selectedSettings.provider))
      void refreshModels(true);
  }
  // A new chat never starts on a model its account's list leaves out (`unlistedModel`): it takes
  // CLI default, while this device keeps the model chosen for the accounts that list it.
  function leaveUnlistedModel() {
    if (!active && unlistedModel(models, selectedSettings.provider, selectedSettings.model))
      changeSettings({ ...selectedSettings, model: '', reasoning: '' });
  }
  /** Asks an account's CLI for its models, once for everything that asks meanwhile. */
  function requestModels(settings: ChatSettings): Promise<ModelCatalog> {
    const key = modelScopeKey(settings);
    let request = modelRequests.get(key);
    if (!request) {
      // A newly created connection must reach native storage before its catalog is queried.
      request = saveQueue
        .then(() => {
          if (!canQueryConnection(settings.connectionId, settings.provider))
            throw new Error('The selected connection is unavailable.');
          return loadModels(settings);
        })
        .then((catalog) => {
          modelCache.set(key, { catalog, checkedAt: Date.now() });
          return catalog;
        })
        .finally(() => {
          modelRequests.delete(key);
        });
      modelRequests.set(key, request);
    }
    return request;
  }
  async function refreshModels(force = true) {
    const generation = ++modelGeneration;
    if ((!active && !selectedLocation) || !canQueryConnection(selectedSettings.connectionId)) {
      modelsLoading = false;
      return;
    }
    const selected = { ...selectedSettings };
    const key = modelScopeKey(selected);
    const cached = modelCache.get(key);
    if (!force && cached && Date.now() - cached.checkedAt < 300_000) {
      models = cached.catalog;
      leaveUnlistedModel();
      modelsLoading = false;
      return;
    }
    modelsLoading = true;
    try {
      const catalog = await requestModels(selected);
      if (generation === modelGeneration && key === modelScopeKey(selectedSettings)) {
        models = catalog;
        leaveUnlistedModel();
        if (notice === modelRefreshWarning) notice = '';
      }
    } catch (error) {
      if (error instanceof OfflineHostError) {
        const connection = workspace.fleet.connections.find((c) => c.id === selected.connectionId);
        const host = connection && executionHost(workspace.fleet, connection.environmentId);
        presence = presence.map((p) => (p.environmentId === host ? { ...p, online: false } : p));
      } else if (
        generation === modelGeneration &&
        canQueryConnection(selected.connectionId, selected.provider)
      )
        notice = modelRefreshWarning;
    } finally {
      if (generation === modelGeneration) modelsLoading = false;
    }
  }
  async function refreshUsage(
    settings: Pick<ChatSettings, 'provider' | 'model' | 'connectionId'> = selectedSettings,
    force = false,
  ) {
    if (
      !canQueryConnection(settings.connectionId, settings.provider) ||
      (!settings.connectionId && !active && !selectedLocation)
    )
      return;
    const key = usageKey(settings);
    if (usageLoading[key]) return;
    usageLoading[key] = true;
    const scope = workspaceStorageScope();
    const revision = accountUsageRevision(settings.connectionId);
    const current = () =>
      scope === workspaceStorageScope() && revision === accountUsageRevision(settings.connectionId);
    try {
      await saveQueue;
      const snapshot = await readUsage(
        settings.provider,
        settings.model,
        force,
        settings.connectionId,
      );
      if (!snapshot || !Array.isArray(snapshot.windows))
        throw new Error('Usage was not reported by this CLI.');
      if (!current()) return;
      snapshot.live = snapshotFor(usageSnapshots, settings)?.live;
      usageSnapshots[key] = { ...snapshot, connectionId: settings.connectionId };
      usageErrors[key] = '';
      keepUsageSoon();
      if (!settings.model && settings.connectionId)
        rememberLimitsShown(settings.provider, settings.connectionId);
    } catch (e) {
      if (current()) usageErrors[key] = String(e);
      // Reading usage renews an expired login first, so a failure can mean it lapsed.
      if (settings.connectionId) void recheckConnections([settings.connectionId], true);
    } finally {
      if (scope === workspaceStorageScope()) {
        usageLoading[key] = false;
        const latest = accountUsageRevision(settings.connectionId);
        if (latest?.accountChanged && (latest.epoch !== revision?.epoch || latest.accountChanged !== revision?.accountChanged))
          void refreshUsage(settings, true);
      }
    }
  }
  function refreshUsageConnection(connectionId: string) {
    const account = workspace.fleet.accounts.find(
      (a) => a.id === workspace.fleet.connections.find((c) => c.id === connectionId)?.accountId,
    );
    if (account)
      void refreshUsage(
        {
          provider: account.provider,
          connectionId,
          model: selectedSettings.connectionId === connectionId ? selectedSettings.model : '',
        },
        true,
      );
  }
  function applyAccountUpdate(update: AccountUpdate, accountChanged: boolean) {
    if (!loaded) return;
    const matching = Object.entries(usageSnapshots).filter(
      ([, snapshot]) =>
        snapshot.connectionId === update.connectionId &&
        snapshot.provider === update.snapshot.provider,
    );
    for (const [key, previous] of matching) {
      usageSnapshots[key] = mergeLiveUsage(accountChanged ? undefined : previous, update);
      usageErrors[key] = '';
    }
    if (!matching.length) {
      const key = usageKey({
        provider: update.snapshot.provider,
        connectionId: update.connectionId,
        model: '',
      });
      usageSnapshots[key] = mergeLiveUsage(undefined, update);
    }
    keepUsageSoon();
    if (accountChanged) {
      const scope = workspaceStorageScope();
      const connection = workspace.fleet.connections.find((c) => c.id === update.connectionId);
      if (
        connection &&
        executionHost(workspace.fleet, connection.environmentId) === installation?.id
      ) {
        connectionStatuses[connection.id] = {
          id: update.snapshot.provider,
          installed: true,
          auth: update.authMode === null ? 'login' : 'unknown',
          detail: 'Account changed. Checking sign-in…',
          version: null,
        };
        void detectConnection(update.snapshot.provider, connection.id)
          .then((status) => {
            const latest = accountUsageRevision(connection.id);
            if (scope !== workspaceStorageScope() || latest?.epoch !== update.epoch || latest.accountChanged !== update.accountChanged)
              return;
            connectionStatuses[connection.id] = status;
            refreshUsageConnection(connection.id);
            if (selectedSettings.connectionId === connection.id) void refreshModels();
          })
          .catch(() => {});
      } else refreshUsageConnection(update.connectionId);
    }
  }
  async function refreshAccountUsage(force = false) {
    await Promise.all(accountUsageTargets.map((settings) => refreshUsage(settings, force)));
  }
  // `/fast` turns Fast mode on or off for the next reply, and `/fast on`, `/fast off` and
  // `/fast default` set it; only a model that offers it turns it on.
  function commandFastMode(command: string) {
    const fastMode =
      command === 'fast'
        ? !selectedSettings.fastMode
        : command === 'fast:default'
          ? undefined
          : command === 'fast:on';
    if (fastMode && !fastOffered) {
      notice = 'This model has no Fast mode.';
      return;
    }
    changeSettings({ ...selectedSettings, fastMode });
    notice = fastMode
      ? (fastModeBlock(currentModel) ??
        (currentModel.fastModeDetail
          ? `Fast mode on for the next reply · ${currentModel.fastModeDetail}`
          : 'Fast mode on for the next reply; it costs more usage.'))
      : fastMode === false
        ? 'Fast mode off for the next reply.'
        : 'Fast mode follows the CLI default.';
  }
  // `/persistent` chooses the Reasoning slider's last stop for the next reply.
  function commandPersistent() {
    if (persistentOffered) chooseReasoning(persistentStop);
    notice = persistentOffered
      ? `${persistentName} reasoning for the next reply.`
      : `This model has no ${persistentName} reasoning.`;
  }
  /**
   * Gives a chat other settings for its next message, and says when (src/lib/queue.ts): after those of
   * each message that waits in it, which another device may have chosen by a clock that is ahead.
   */
  function choose(conversation: Conversation, settings: ChatSettings) {
    const waiting = queued[conversation.id] ?? [];
    conversation.settings = settings;
    conversation.chosenAt = choiceTime([conversation, ...waiting].map((of) => of.chosenAt));
  }
  // `picked` names what the user chose in the Agent, Model or Reasoning picker, which new chats
  // then start with. Nothing else is remembered (requested 2026-12-20: "The app shouldn't update
  // the last selected option (model and reasoning) just because I went to a chat with a different
  // configuration (only my manual pick should matter)"): neither a chat's own settings as it is
  // opened or sent in, nor Fast mode, Plan mode, instructions or what the app chooses by itself.
  function changeSettings(settings: ChatSettings, picked?: 'agent' | 'model' | 'reasoning') {
    if (!loaded) return;
    // Only the next request's account, model, reasoning, Fast mode and Persistent mode may change
    // while a reply is running.
    if (
      activeRunning &&
      (settings.provider !== selectedSettings.provider ||
        !!settings.planMode !== !!selectedSettings.planMode ||
        settings.outputSchema !== selectedSettings.outputSchema ||
        settings.maxThinkingTokens !== selectedSettings.maxThinkingTokens ||
        settings.fallbackModel !== selectedSettings.fallbackModel ||
        settings.instructions !== selectedSettings.instructions)
    )
      return;
    // The agent stays fixed; its account may change between replies to an offered one.
    if (
      active &&
      (settings.provider !== active.settings.provider ||
        (settings.connectionId !== active.settings.connectionId &&
          !switchableConnections.some((c) => c.id === settings.connectionId)))
    )
      return;
    settingsRevision++;
    if (workflowChat) {
      // A model or reasoning chosen leaves the agent workflows start with as it was.
      if (picked === 'agent')
        rememberWorkflowAgent({
          provider: settings.provider,
          connectionId: settings.connectionId ?? '',
        });
      else if (picked)
        rememberWorkflowAgent(
          {
            provider: settings.provider,
            ...(picked === 'model' ? { model: settings.model } : {}),
            reasoning: settings.reasoning,
          },
          false,
        );
    } else if (picked === 'agent') rememberAgent(workspace.preferences, settings);
    else if (picked === 'model') rememberModel(workspace.preferences, settings);
    else if (picked === 'reasoning') rememberReasoning(workspace.preferences, settings);
    // An account chosen for a new chat stays, whatever the accounts' usage.
    if (picked === 'agent' && !active) followBalance(false);
    if (active) {
      choose(active, settings);
      active.updatedAt = new Date().toISOString();
      saveSoon(active.id);
    } else {
      // A new chat's settings live in its draft; only the remembered choices are saved.
      draftSettings = settings;
      saveLocalSoon();
    }
  }
  function chooseProvider(value: string) {
    if (active) return;
    if (selectedLocation && !availableProviders.includes(value as ProviderId)) return;
    const settings = settingsFor(
      workspace.preferences,
      value as ProviderId,
      workspace.autoCompactDefaults,
    );
    if (workflowChat) {
      const remembered = workflowAgent(value as ProviderId);
      if (remembered.model) settings.model = remembered.model;
      settings.reasoning = remembered.reasoning;
    }
    if (selectedLocation)
      settings.connectionId = preferredConnection(settings.provider, selectedLocation);
    const model = models[settings.provider].find((m) => m.id === settings.model);
    if (
      !workflowChat &&
      workspace.preferences.reasoningByProvider[settings.provider]?.[settings.model] ===
        undefined &&
      model
    )
      settings.reasoning = model.defaultReasoning;
    changeSettings(
      {
        ...settings,
        instructions: selectedSettings.instructions,
        outputSchema: settings.provider === 'gemini' ? undefined : selectedSettings.outputSchema,
      },
      'agent',
    );
  }
  function chooseAgent(value: string) {
    const option = agentOptions.find((option) => option.id === value);
    if (!option) return;
    selectAgent(option);
    // An account that needs signing in is chosen and shown in Connections, where its sign-in is.
    if (option.attention && option.connectionId) openConnections(option.connectionId);
  }
  function selectAgent(option: (typeof agentOptions)[number]) {
    if (active) {
      // Only another account of the same agent may take over an existing conversation, from its
      // next message on, also while a reply runs.
      if (!option.connectionId || !switchableConnections.some((c) => c.id === option.connectionId))
        return;
      changeSettings({ ...selectedSettings, connectionId: option.connectionId }, 'agent');
      return;
    }
    if (!option.id.startsWith('connection:')) {
      chooseProvider(option.provider);
      return;
    }
    if (!option.connectionId || !canChooseConnection(option.connectionId)) return;
    const settings =
      option.provider === selectedSettings.provider
        ? selectedSettings
        : settingsFor(workspace.preferences, option.provider, workspace.autoCompactDefaults);
    changeSettings(
      {
        ...settings,
        connectionId: option.connectionId,
        instructions: selectedSettings.instructions,
        outputSchema: settings.provider === 'gemini' ? undefined : selectedSettings.outputSchema,
      },
      'agent',
    );
  }
  // Connections opened for an account scrolls to it and marks it until the page is left, so
  // the chat and its draft are kept for the way back.
  function openConnections(connectionId?: string) {
    connectionsHighlight = connectionId ?? '';
    view = 'connections';
  }
  $effect(() => {
    if (view !== 'connections') untrack(() => (connectionsHighlight = ''));
  });
  function chooseModel(model: string) {
    const chosen = availableModels.find((m) => m.id === model);
    const levels = chosen?.reasoningLevels ?? [];
    // A workflow chat keeps its reasoning where the model has it, else the model's highest.
    const reasoning = workflowChat
      ? levels.includes(selectedSettings.reasoning)
        ? selectedSettings.reasoning
        : highestReasoning(levels)
      : (workspace.preferences.reasoningByProvider[selectedSettings.provider]?.[model] ??
        chosen?.defaultReasoning ??
        '');
    // Codex refuses a model its Persistent mode, unlike a Fast tier it does not offer.
    const leaves = persistent && !chosen?.persistent;
    changeSettings(
      {
        ...selectedSettings,
        model,
        reasoning,
        ...(leaves ? { persistent: false } : {}),
      },
      'model',
    );
  }
  // A chat started on a computer or in a folder is revealed in the sidebar and focused, unless
  // `reveal` is false, as when Move to history continues in the folder it left. `connectionId`
  // is an account the user named for the chat unless `named` is false, as for `/new`, which
  // goes on from the chat it was typed in.
  function newChat(
    provider?: ProviderId,
    connectionId?: string,
    location?: ChatLocation,
    computerId?: string,
    reveal = true,
    named = true,
    // A chat that starts a workflow or mission, or becomes a workflow's assistant chat.
    flow?: ScratchWorkflow,
  ) {
    if (!loaded || selectingLocation) return;
    // Opening a chat on a computer can register its CLI logins as connections.
    const connections = workspace.fleet.connections.length;
    templatesOpen = false;
    sidebarOpen = false;
    folderBrowserOpen = false;
    locationGeneration++;
    if (!flow) conversationScope = 'active';
    locationPending = false;
    draftSettings = settingsFor(workspace.preferences, provider, workspace.autoCompactDefaults);
    if (flow) {
      // Claude at its maximum reasoning, until other choices are remembered.
      const agent = workflowAgent(provider);
      // The auto-compaction size of the agent it starts with, which can be another one.
      draftSettings = withStartingSize(
        {
          ...draftSettings,
          provider: agent.provider,
          ...(agent.model ? { model: agent.model } : {}),
          reasoning: agent.reasoning,
          instructions: '',
          // The account chosen last, where it is connected.
          ...(agent.connectionId && agent.connectionId !== WORKFLOW_ACCOUNT
            ? { connectionId: agent.connectionId }
            : {}),
        },
        workspace.autoCompactDefaults,
      );
    }
    // A new chat on a WSL folder runs inside its distribution, whichever folder or recent
    // location it starts from.
    const recent = (workspace.preferences.recentLocations ?? []).map((l) =>
      insideDistribution(workspace.fleet, l),
    );
    draftLocation = location
      ? insideDistribution(workspace.fleet, { ...location })
      : computerId
        ? undefined
        : recent.find((l) => locationConnections(workspace.fleet, l).length);
    if (computerId) draftComputerId = computerId;
    draftBranch = undefined;
    draftWorktree = undefined;
    const connection = workspace.fleet.connections.find((c) => c.id === connectionId);
    // An account named for the chat is the user's choice; otherwise balancing may choose one.
    draftBalanced = !!workspace.preferences.balanceAccounts && !(connection && named);
    if (connection) {
      const environment = workspace.fleet.environments.find(
        (e) => e.id === connection.environmentId,
      );
      draftComputerId = environment ? computerViewId(environment) : '';
      draftLocation =
        recent.find((l) => locationExecutionId(l) === connection.environmentId) ??
        (environment
          ? { computerId: environment.computerId, environmentId: environment.id, path: '' }
          : undefined);
      draftSettings.connectionId = connection.id;
    } else {
      draftLocation ??= standaloneLocation(draftComputerId);
      if (draftLocation) {
        ensureLocationConnections(workspace.fleet, draftLocation, loginIdentities());
        draftComputerId = locationComputerId(draftLocation);
        draftSettings = settingsAtLocation(draftSettings, draftLocation);
      } else delete draftSettings.connectionId;
    }
    draftLastBranch = lastBranchAt(draftLocation);
    if (draftLocation && !draftLocation.path) {
      const scope = { ...draftLocation };
      ensureLocationConnections(workspace.fleet, scope, loginIdentities());
      if (workspace.fleet.connections.length !== connections) saveSettingsSoon();
      void saveQueue
        .then(() => refreshConnections(scope, true))
        .catch((e) => {
          notice = String(e);
        });
    } else if (workspace.fleet.connections.length !== connections) saveSettingsSoon();
    activeId = null;
    // Each new chat is a scratch chat of its own; the one left behind stays if it has content.
    scratchId = crypto.randomUUID();
    scratches.push({
      id: scratchId,
      computerId: draftComputerId,
      location: draftLocation && $state.snapshot(draftLocation),
      settings: $state.snapshot(draftSettings),
      createdAt: Date.now(),
      title: '',
      filled: false,
      balanced: draftBalanced,
      ...(flow ? { workflow: flow } : {}),
    });
    switchDraft(currentDraftKey());
    editorOpen = false;
    contextOpen = false;
    timeReportOpen = null;
    view = 'chat';
    if (reveal && (location || computerId)) {
      query = '';
      const computerKey = `active/${location ? locationComputerId(location) : computerId}`;
      collapsedGroups[computerKey] = false;
      if (location) collapsedGroups[`${computerKey}/${locationKey(location)}`] = false;
      void tick().then(() => composerInput?.focus());
    }
    // Chat from Connections and `/new` name the agent and account to start with, never a model or
    // reasoning. An account balancing chooses is no choice of the user's to remember.
    if (provider && !flow) {
      rememberAgent(
        workspace.preferences,
        draftBalanced ? { provider: draftSettings.provider } : draftSettings,
      );
      saveLocalSoon();
    }
  }
  // On another computer a chat keeps its account when that account is connected there.
  function preferredConnection(provider: ProviderId, location: ChatLocation, accountId?: string) {
    const candidates = locationConnections(workspace.fleet, location, provider);
    const remembered = workspace.preferences.connectionByProvider?.[provider];
    const kept = accountId ? candidates.find((c) => c.accountId === accountId) : undefined;
    return (
      kept?.id ??
      candidates.find((c) => c.id === remembered)?.id ??
      candidates.find((c) => c.profile === 'existing' && connectionStatus(c.id)?.installed)?.id ??
      candidates[0]?.id
    );
  }
  function chooseComputer(id: string) {
    if (active || activeRunning || selectingLocation || id === selectedComputerId) return;
    const location = standaloneLocation(id);
    folderBrowserOpen = false;
    if (location) {
      void chooseLocation(location, true).catch((e) => (notice = String(e)));
      return;
    }
    locationGeneration++;
    draftComputerId = id;
    draftLocation = undefined;
    draftBranch = undefined;
    draftLastBranch = undefined;
    draftWorktree = undefined;
    draftSettings = { ...draftSettings, connectionId: undefined };
    locationPending = true;
  }
  function standaloneLocation(computerId: string): ChatLocation | undefined {
    const environment = computerViews(workspace.fleet).find((c) => c.id === computerId)?.environments[0];
    return environment
      ? { computerId: environment.computerId, environmentId: environment.id, path: '' }
      : undefined;
  }
  function settingsAtLocation(settings: ChatSettings, location: ChatLocation): ChatSettings {
    const installed = providerIds.filter((p) =>
      locationConnections(workspace.fleet, location, p).some(
        (c) => connectionStatus(c.id)?.installed,
      ),
    );
    const supported = providerIds.filter(
      (p) => locationConnections(workspace.fleet, location, p).length,
    );
    const provider = installed.includes(settings.provider)
      ? settings.provider
      : (installed[0] ??
        (supported.includes(settings.provider) ? settings.provider : supported[0]) ??
        settings.provider);
    return {
      ...(provider === settings.provider
        ? settings
        : settingsFor(workspace.preferences, provider, workspace.autoCompactDefaults)),
      instructions: settings.instructions,
      outputSchema: provider === 'gemini' ? undefined : settings.outputSchema,
      connectionId: preferredConnection(
        provider,
        location,
        workspace.fleet.connections.find((c) => c.id === settings.connectionId)?.accountId,
      ),
    };
  }
  async function chooseLocation(location: ChatLocation, verified = false) {
    if (active || activeRunning || selectingLocation) return;
    location = insideDistribution(workspace.fleet, location);
    if (selectedLocation && locationKey(location) === locationKey(selectedLocation)) return;
    const generation = ++locationGeneration;
    const conversationId = activeId;
    selectingLocation = true;
    try {
      if (!verified && location.path) {
        const listing = await listFolders(location.environmentId, location.path);
        location = { ...location, path: listing.path };
      }
      if (generation !== locationGeneration || conversationId !== activeId) return;
      const connections = workspace.fleet.connections.length;
      ensureLocationConnections(workspace.fleet, location, loginIdentities());
      const sameComputer = selectedComputerId === locationComputerId(location);
      // Another computer has accounts of its own to balance the chat between.
      if (!sameComputer) balanceAfresh();
      const settings = sameComputer
        ? { ...selectedSettings }
        : settingsAtLocation(selectedSettings, location);
      draftLocation = { ...location };
      draftBranch = undefined;
      draftLastBranch = lastBranchAt(location);
      draftWorktree = undefined;
      locationPending = false;
      draftComputerId = locationComputerId(location);
      rememberLocation(workspace, location);
      // What a computer gives the chat by itself is no choice of the user's to remember.
      changeSettings(settings);
      const revision = settingsRevision;
      // The folder joins this device's recent ones; new connections belong to every device.
      if (workspace.fleet.connections.length !== connections) await persistSettings();
      else await persistLocal();
      // CLI availability belongs to the environment, not each folder. Reuse known results.
      void (async () => {
        await refreshConnections(location, true);
        if (paired) await syncNow();
        if (
          generation !== locationGeneration ||
          conversationId !== activeId ||
          revision !== settingsRevision ||
          !selectedLocation ||
          locationKey(selectedLocation) !== locationKey(location) ||
          JSON.stringify(selectedSettings) !== JSON.stringify(settings)
        )
          return;
        const resolved = sameComputer
          ? selectedSettings
          : settingsAtLocation(selectedSettings, location);
        if (JSON.stringify(resolved) !== JSON.stringify(selectedSettings)) changeSettings(resolved);
      })().catch((e) => {
        notice = String(e);
      });
    } finally {
      selectingLocation = false;
    }
  }
  // Chats deleted on another device leave no CLI process parked here. Deletion closes a chat
  // wherever it happens; History moves arriving by sync may be another computer's startup.
  function releaseDeleted(ids: Iterable<string>) {
    for (const id of ids) {
      forgetChat(id);
      void releaseConversation(id, undefined, true).catch(() => {});
    }
  }
  // Moves a conversation to History. The open chat gives way to the Active conversation listed
  // below it in its folder, else above it there (a search match first), or to a new chat in that
  // folder when none is left, never to another folder's chat. From the sidebar, the view and the
  // phone drawer stay as they are.
  // Comparisons: one task sent as several runs, each a chat of its own,
  // shown side by side.
  type CompareDraft = {
    choices: { id: string; settings: ChatSettings; count: number }[];
    oneAtATime: boolean;
  };
  // The runs a new chat in Compare mode sends, by scratch chat, in this window's memory only.
  let compareDrafts = $state<Record<string, CompareDraft>>({});
  let comparing = $state(false);
  // Comparisons whose run is open as a chat of its own instead of the comparison.
  let comparisonRunOpen = $state<Record<string, boolean>>({});
  let comparisonDialog = $state<{ id: string; kind: 'apply' | 'remove' } | null>(null);
  // The chat whose worktree is to be removed.
  let worktreeDialog = $state<string | null>(null);
  const compareDraft = $derived(
    !active && !currentScratch?.workflow ? compareDrafts[scratchId] : undefined,
  );
  // New chats that start on a branch or in a worktree of their own, from the
  // repositories of their folders.
  const repositories = new Repositories(readRepository);
  let branchPickerOpen = $state(false);
  // Whether the computer that has a folder answers about its repository: this one does, and
  // others say so.
  function readsRepositories(environmentId: string) {
    const host = executionHost(workspace.fleet, environmentId);
    if (desktop() && host === installation?.id) return true;
    return presence.some((p) => p.environmentId === host && p.repositories);
  }
  const startFolder = $derived(
    !active &&
      !currentScratch?.workflow &&
      !compareDraft &&
      selectedLocation?.path &&
      readsRepositories(selectedLocation.environmentId)
      ? selectedLocation
      : undefined,
  );
  const startRepository = $derived.by(() => {
    const repository = startFolder && repositories.at(startFolder);
    return repository?.repository ? repository : undefined;
  });
  // Whether the new chat gets a worktree: as chosen for it, else as last chosen in its folder.
  const startApart = $derived(
    !!startFolder &&
      (draftWorktree ??
        !!workspace.preferences.worktreeFolders?.includes(locationKey(startFolder))),
  );
  // The branch the new chat asks for: the one chosen for it, else the one last chosen there.
  const startBranch = $derived(
    askedBranch(startRepository, startApart, draftBranch, draftLastBranch),
  );
  // A folder's repository is read as a new chat shows it and as its branches are listed, and again
  // when the reader returns to the window.
  const startKey = $derived(startFolder ? locationKey(startFolder) : '');
  $effect(() => {
    if (!loaded || !startKey) return;
    untrack(() => startFolder && void repositories.read(startFolder));
  });
  $effect(() => {
    if (branchPickerOpen) untrack(() => startFolder && void repositories.read(startFolder));
  });
  // New worktrees go to another folder from now on, which their computer tells with each repository.
  function worktreesMoved() {
    repositories.moved();
    if (startFolder) void repositories.read(startFolder);
  }
  function chooseWorktree(apart: boolean) {
    if (!startFolder) return;
    draftWorktree = apart;
    const key = locationKey(startFolder);
    const others = (workspace.preferences.worktreeFolders ?? []).filter((k) => k !== key);
    workspace.preferences.worktreeFolders = apart ? [...others, key] : others;
    saveLocalSoon();
  }
  // The branch chosen for this chat is the next one's in its folder.
  function chooseBranch(branch: string) {
    draftBranch = branch;
    if (!startFolder || !startRepository) return;
    keepLastBranch(startFolder, asLastBranch(startRepository, branch));
  }
  // The branch last chosen for a new chat in a folder, which another one there begins with.
  function lastBranchAt(location?: ChatLocation): LastBranch | undefined {
    const key = location?.path && locationKey(location);
    return key ? $state.snapshot(workspace.preferences.branchByFolder?.[key]) : undefined;
  }
  function keepLastBranch(location: ChatLocation, last: LastBranch) {
    const others = workspace.preferences.branchByFolder;
    workspace.preferences.branchByFolder = { ...others, [locationKey(location)]: last };
    saveLocalSoon();
  }
  // A chat put a folder on the branch chosen for it. From here on the folder's own branch says
  // where the chats without a worktree start, wherever it goes next.
  function leaveLastBranch(location: ChatLocation) {
    const last = lastBranchAt(location);
    if (last?.on) keepLastBranch(location, { branch: last.branch });
  }
  type ChatStart = { id: string; location: ChatLocation; worktree?: ChatWorktree };
  // A branch switch that waits for the reader's decision.
  let switching = $state.raw<{
    location: ChatLocation;
    branch: string;
    current: string;
    working: number;
    changes?: Extract<Switched, { result: 'changes' }>;
    close: (switched?: Switched) => void;
  } | null>(null);
  /**
   * Prepares where a new chat starts, as its composer shows: its folder is put on the branch chosen.
   * One in a worktree of its own starts at once where that is to be, which its computer makes as the
   * chat's first reply begins; one that does not say where that is makes it first. Nothing when that
   * failed or was given up, which keeps the draft.
   */
  async function prepareStart(location: ChatLocation, text: string): Promise<ChatStart | undefined> {
    const id = crypto.randomUUID();
    const folder = $state.snapshot(location);
    const key = scratchId;
    const session = workspaceSession;
    const apart = startApart;
    const [own, last] = [draftBranch, draftLastBranch];
    const chosen = startBranch;
    if (!apart && !chosen) return { id, location: folder };
    const inItsOwn = (known?: Repository): ChatStart | undefined => {
      if (!apart || !known?.apart) return;
      const { path, branch } = worktreeAt(known.apart, id, text);
      const base = startingBranch(known, askedBranch(known, true, own, last));
      const worktree = { id, folder: folder.path, branch, ...(base ? { base } : {}) };
      return { id, location: { ...folder, path }, worktree };
    };
    const atOnce = inItsOwn(repositories.at(folder));
    if (atOnce) return atOnce;
    starting[key] = {
      id,
      status: apart ? 'Making the worktree…' : `Switching to ${chosen}…`,
      apart,
    };
    attachmentError = '';
    const wanted = () => session === workspaceSession && starting[key]?.id === id;
    try {
      // The folder may have been put on another branch since it was read.
      const repository =
        (apart && repositories.whole(folder)) ||
        (await repositories.read(folder)) ||
        // A worktree or a branch that was chosen is not passed over where it could not be read: its
        // computer is asked again, and says why.
        (apart || own ? await readRepository(folder) : undefined);
      if (!wanted()) return;
      const ready = inItsOwn(repository);
      if (ready) return ready;
      // So the one last chosen may hold no longer.
      const asked = askedBranch(repository, apart, own, last);
      const branch = asked && repository?.branches.find((known) => known.name === asked);
      if (!repository?.repository || (!apart && (!branch || branch.name === repository.current)))
        return { id, location: folder };
      if (apart) {
        const made = await createWorktree(
          folder,
          id,
          worktreeName(text),
          branch ? branch.name : undefined,
        );
        if (!wanted()) {
          if (session === workspaceSession)
            // Nobody saw it yet: whatever is in it goes.
            void removeWorktree(folder.environmentId, id, { lost: {}, forget: true }).catch(
              () => {},
            );
          return;
        }
        return {
          id,
          location: { ...folder, path: made.path },
          worktree: {
            id,
            folder: folder.path,
            branch: made.branch,
            ...(made.base ? { base: made.base } : {}),
          },
        };
      }
      if (!branch) return;
      // Chats replying in the folder would find it on another branch.
      const working = branch.worktree
        ? 0
        : workspace.conversations.filter(
            (c) =>
              c.location &&
              locationKey(c.location) === locationKey(folder) &&
              conversationRunning(c),
          ).length;
      let switched = working ? undefined : await switchBranch(folder, branch.name);
      if (!switched || switched.result === 'changes') {
        const changes = switched;
        switched = await new Promise<Switched | undefined>((resolve) => {
          switching = {
            location: folder,
            branch: branch.name,
            current: repository.current ?? repository.commit ?? '',
            working,
            ...(changes ? { changes } : {}),
            close: (result) => {
              switching = null;
              resolve(result);
            },
          };
        });
      }
      if (switched?.result === 'done' && session === workspaceSession) leaveLastBranch(folder);
      if (!switched || !wanted()) return;
      void repositories.read(folder);
      return switched.result === 'elsewhere'
        ? {
            id,
            location: { ...folder, path: switched.path },
            worktree: {
              ...(switched.id ? { id: switched.id } : {}),
              folder: folder.path,
              branch: branch.name,
              ...(switched.base ? { base: switched.base } : {}),
            },
          }
        : { id, location: folder };
    } catch (error) {
      if (!wanted()) return;
      const reason = String(error).replace(/^Error: /, '');
      if (!activeId && scratchId === key) attachmentError = reason;
      else notice = `A new chat could not start: ${reason}`;
    } finally {
      if (wanted()) delete starting[key];
    }
  }
  // The chats that work in a chat's worktree: that chat and its forks.
  const worktreeChats = (id: string) =>
    workspace.conversations.filter((c) => c.worktree?.id === id);
  // Lets go of the parked CLIs whose working folder is a worktree, and of the prompt cache each
  // held, since compacting the idle chat for it would make the worktree again.
  async function releaseWorktree(id: string) {
    for (const chat of worktreeChats(id)) {
      if (conversationRunning(chat)) throw new Error('A reply is running in it.');
      await releaseChatProcess(chat.id, chat.settings.connectionId).catch(() => {});
      const reply = chat.messages.findLast((m) => m.role === 'assistant');
      if (!reply?.usage?.cache) continue;
      const { cache: _cache, ...usage } = reply.usage;
      reply.usage = usage;
      void persistChat(chat.id);
    }
  }
  // The worktree of a chat that was deleted goes with it, unless another chat works in it, and with
  // what its user agreed to lose of it.
  async function dropWorktree(
    { worktree, location }: Pick<Conversation, 'worktree' | 'location'>,
    held?: HeldWork,
  ) {
    if (!worktree?.id || !location || worktreeChats(worktree.id).length) return;
    const lost = held && lostWork(held) ? held : undefined;
    await removeWorktree(location.environmentId, worktree.id, { lost, forget: true });
  }
  // A chat deleted on another device: the computer that made its worktree removes it, unless it
  // holds work nobody was asked about.
  function dropDeleted(chats: Conversation[]) {
    for (const chat of chats)
      if (
        desktop() &&
        chat.location &&
        executionHost(workspace.fleet, chat.location.environmentId) === installation?.id
      )
        void dropWorktree(chat).catch(() => {});
  }
  const activeComparison = $derived(active ? comparisonsByChat.get(active.id) : undefined);
  const comparisonGrid = $derived(
    !!activeComparison &&
      !!active &&
      leadChat(activeComparison) === active.id &&
      !comparisonRunOpen[activeComparison.id],
  );
  // A panel that opens or closes beside the chat, or gives way to one of another width, makes its
  // text narrower or wider, and the column's padding changes with it, which turns the browser's own
  // scroll anchoring off. So a chat being read above its end is held where it is, as one shown
  // again is.
  let besidePanel: { chat: string | null; shown?: string } = { chat: null };
  $effect.pre(() => {
    const panel =
      shownArtifact?.mode === 'panel' ? 'artifact' : subagentShown ? 'subagent' : undefined;
    const next = { chat: panelChat, shown: roomBeside ? panel : undefined };
    untrack(() => {
      const last = besidePanel;
      besidePanel = next;
      const scroll = chatScroll,
        column = chatColumn;
      if (last.chat !== next.chat || last.shown === next.shown) return;
      if (!scroll?.isConnected || !column) return;
      // The reader is where they scrolled to, though the browser has yet to report it.
      scrolled();
      if (nearBottom) return;
      if (!heldPlace) {
        const place = readPlace(scroll, column);
        const found = place && findPlace(scroll, column, place);
        if (found?.complete) holdPlace({ anchor: found.anchor });
      }
      // At once, since a scroll under way would end the hold before the chat was resized.
      void tick().then(keepPlace);
    });
  });
  /** A run's model, reasoning and account, as the run picker and its column name it. */
  function runLabel(settings: ChatSettings, modelName?: string) {
    const catalog = modelCache.get(modelScopeKey(settings))?.catalog ?? fallbackModels;
    const name =
      modelName ||
      selectedModelName(settings.model, modelChoices(catalog, settings.provider, settings.model));
    const effort = persists(settings) ? persistentName : reasoningName(settings.reasoning);
    const label = [name, effort, ...(settings.fastMode ? ['Fast'] : [])]
      .filter(Boolean)
      .join(' · ');
    const account = settings.connectionId
      ? accountName(workspace.fleet, settings.connectionId)
      : undefined;
    return {
      label,
      mark: modelMark(settings.provider, name),
      ...(account
        ? {
            account: {
              name: account,
              color: connectionColor(settings.connectionId) ?? 'var(--account-gray)',
            },
          }
        : {}),
    };
  }
  const comparedRuns = $derived.by((): ComparedRun[] => {
    const comparison = activeComparison;
    if (!comparison || !comparisonGrid) return [];
    const shown = comparison.runs.map((run) => {
      const chat = heldChat(run.conversationId);
      const reply = chat?.messages.find((m) => m.role === 'assistant');
      const named = chat
        ? runLabel(reply?.settings ?? chat.settings, reply ? replyModelName(reply) : undefined)
        : { label: 'Deleted run', mark: modelMark('claude', '') };
      return {
        id: run.conversationId,
        chat,
        ...named,
        ...(run.branch && !comparison.removed ? { branch: run.branch } : {}),
        key: `${named.label}|${chat?.settings.connectionId ?? ''}`,
      };
    });
    // Runs of the same model, reasoning and account are numbered.
    const counts = new Map<string, number>();
    for (const run of shown) counts.set(run.key, (counts.get(run.key) ?? 0) + 1);
    const seen = new Map<string, number>();
    return shown.map(({ key, ...run }) => {
      if ((counts.get(key) ?? 0) < 2) return run;
      const repeat = (seen.get(key) ?? 0) + 1;
      seen.set(key, repeat);
      return { ...run, repeat };
    });
  });
  // Whether this computer made a comparison's worktrees, which only it can apply or remove.
  const madeHere = (comparison: Comparison) =>
    desktop() &&
    !!comparison.location &&
    executionHost(workspace.fleet, comparison.location.environmentId) === installation?.id;
  function toggleCompare() {
    if (compareDrafts[scratchId]) delete compareDrafts[scratchId];
    else
      compareDrafts[scratchId] = {
        choices: [
          {
            id: crypto.randomUUID(),
            settings: structuredClone($state.snapshot(selectedSettings)),
            count: 1,
          },
        ],
        oneAtATime: false,
      };
    attachmentError = '';
    void tick().then(() => composerInput?.focus());
  }
  const sameRun = (a: ChatSettings, b: ChatSettings) =>
    a.provider === b.provider &&
    (a.connectionId ?? '') === (b.connectionId ?? '') &&
    a.model === b.model &&
    a.reasoning === b.reasoning &&
    persists(a) === persists(b) &&
    !!a.fastMode === !!b.fastMode;
  // Adds the agent, model and reasoning chosen now, or runs them once more when they are there.
  function addCompareChoice() {
    const draft = compareDrafts[scratchId];
    if (!draft) return;
    const settings = structuredClone($state.snapshot(selectedSettings));
    const same = draft.choices.find((choice) => sameRun(choice.settings, settings));
    if (same) same.count++;
    else draft.choices.push({ id: crypto.randomUUID(), settings, count: 1 });
    attachmentError = '';
  }
  function setCompareCount(id: string, count: number) {
    const draft = compareDrafts[scratchId];
    if (!draft) return;
    if (count > 0) {
      const choice = draft.choices.find((c) => c.id === id);
      if (choice) choice.count = count;
    } else draft.choices = draft.choices.filter((choice) => choice.id !== id);
  }
  /**
   * Sends the composer's task as a comparison: a chat per run, each in a git worktree of the folder
   * made from one snapshot of it, or without a folder in a Standalone folder of its own.
   */
  async function sendComparison() {
    const draft = compareDraft,
      key = scratchId,
      sentDraft = composerDraftKey;
    if (!draft || comparing || !loaded) return;
    const text = prompt.trim();
    const images = attachedImages;
    if (!text && !images.length) return;
    const choices = $state.snapshot(draft.choices);
    const settingsList = choices.flatMap((choice) =>
      Array.from({ length: choice.count }, () => choice.settings),
    );
    if (settingsList.length < 2) {
      attachmentError = 'Add another run.';
      return;
    }
    const location = selectedLocation ? structuredClone($state.snapshot(selectedLocation)) : undefined;
    // One chosen before another computer was is not of this one, also without a folder.
    const here = location && locationConnections(workspace.fleet, location).map((c) => c.id);
    for (const { settings } of choices)
      if (
        (here && !here.includes(settings.connectionId ?? '')) ||
        !readyToSend({ settings, location } as Conversation)
      ) {
        attachmentError = `${runLabel(settings).label} cannot run on this computer now.`;
        return;
      }
    const id = crypto.randomUUID();
    const session = workspaceSession;
    comparing = true;
    attachmentError = '';
    try {
      const stored = images.length ? await storeChatImages(images) : [];
      let made: Awaited<ReturnType<typeof createComparisonWorktrees>> | undefined;
      if (location?.path) {
        if (!desktop() || executionHost(workspace.fleet, location.environmentId) !== installation?.id)
          throw new Error('Compare in a project folder from Agent Studio on its computer.');
        made = await createComparisonWorktrees(
          location.environmentId,
          location.path,
          id,
          settingsList.length,
        );
      }
      if (session !== workspaceSession) return;
      const now = new Date().toISOString();
      const chats: Conversation[] = settingsList.map((settings, i) => ({
        id: crypto.randomUUID(),
        settings: structuredClone(settings),
        ...(location
          ? { location: { ...location, ...(made ? { path: made.worktrees[i].path } : {}) } }
          : {}),
        title: text.slice(0, 80) || 'Image conversation',
        titleStatus: 'pending',
        createdAt: now,
        updatedAt: now,
        messages: [],
      }));
      for (const chat of chats) addUserMessage(chat, { text, images: stored }, now);
      workspace.conversations.unshift(...chats);
      workspace.comparisons = withComparison($state.snapshot(workspace.comparisons), {
        id,
        createdAt: now,
        ...(location ? { location } : {}),
        isolation: made ? 'worktree' : 'standalone',
        runs: chats.map((chat, i) => ({
          conversationId: chat.id,
          ...(made ? { worktree: i, branch: made.worktrees[i].branch } : {}),
        })),
        ...(draft.oneAtATime ? { oneAtATime: true } : {}),
        at: now,
      });
      saveSettingsSoon();
      prompt = '';
      clearImages();
      forgetDraft(sentDraft);
      delete compareDrafts[key];
      const live = chats.map((chat) => heldChat(chat.id)!);
      activeId = live[0].id;
      composerDraftKey = draftKey.chat(live[0].id);
      dropScratch(sentDraft);
      for (const chat of draft.oneAtATime ? live.slice(1) : []) void persistChat(chat.id);
      for (const chat of draft.oneAtATime ? live.slice(0, 1) : live) startRun(chat);
      void nameComparison(live[0], text, location);
    } catch (error) {
      if (session === workspaceSession) attachmentError = String(error).replace(/^Error: /, '');
    } finally {
      if (session === workspaceSession) comparing = false;
    }
  }
  // The model a reply of a chat that is not open is sent to, as its heading names it.
  function sentModelName(settings: ChatSettings) {
    const { provider, model } = settings;
    const catalog = modelCache.get(modelScopeKey(settings))?.catalog ?? fallbackModels;
    return selectedModelName(model, modelChoices(catalog, provider, model));
  }
  function startRun(conversation: Conversation) {
    void startReply(conversation, {
      now: new Date().toISOString(),
      modelName: sentModelName(conversation.settings),
    });
  }
  function startWaitingRun(id: string) {
    const chat = heldChat(id);
    if (chat && !conversationRunning(chat) && !chat.messages.some((m) => m.role === 'assistant'))
      startRun(chat);
  }
  // The next run of a comparison that runs one at a time, once none runs, started by the
  // computer that runs it.
  function advanceComparison(id: string) {
    const comparison = comparisonsByChat.get(id);
    // This computer's app starts the next run itself (src-tauri/core/src/sends/watch.rs).
    if (!comparison?.oneAtATime || appSendsMessages()) return;
    const chats = new Map(
      comparison.runs.flatMap((run) => {
        const chat = heldChat(run.conversationId);
        return chat ? [[run.conversationId, chat] as const] : [];
      }),
    );
    // One a stop cut off goes on first, once its user says so.
    const cut = [...chats.values()].some((chat) => cutOffReply(chat));
    if (cut || comparisonRunning(comparison, chats)) return;
    const next = waitingRuns(comparison, chats)[0];
    if (next && runsHere(next.settings.connectionId)) startRun(next);
  }
  // One title names a comparison: its first run's, which the other runs take.
  async function nameComparison(lead: Conversation, text: string, location?: ChatLocation) {
    const session = workspaceSession;
    await nameConversation(
      lead.id,
      lead.settings.provider,
      text || 'A conversation about attached images',
      lead.title,
      lead.settings.connectionId,
    );
    if (session !== workspaceSession) return;
    const named = heldChat(lead.id);
    const comparison = comparisonsByChat.get(lead.id);
    if (!named || !comparison || named.titleStatus === 'pending') return;
    for (const run of comparison.runs.slice(1)) {
      const chat = heldChat(run.conversationId);
      if (!chat || chat.titleStatus !== 'pending') continue;
      chat.title = named.title;
      chat.titleStatus = named.titleStatus;
      if (named.titleSource) chat.titleSource = { ...named.titleSource };
      saveSoon(chat.id);
    }
    void chooseFolderIcon(session, lead.id, location, lead.settings, text);
  }
  function pickRun(comparisonId: string, conversationId: string | undefined) {
    workspace.comparisons = changedComparison(
      $state.snapshot(workspace.comparisons),
      comparisonId,
      () => ({ picked: conversationId }),
    );
    saveSettingsSoon();
  }
  // A run's own chat, to read it whole or go on with it.
  function openComparisonRun(id: string) {
    const chat = heldChat(id);
    const comparison = comparisonsByChat.get(id);
    if (!chat || !comparison) return;
    openConversation(chat);
    comparisonRunOpen[comparison.id] = true;
  }
  function openComparison(comparison: Comparison) {
    const lead = heldChat(leadChat(comparison));
    if (lead) openConversation(lead);
  }
  // Lets go of the runs' parked CLIs, whose working folders are the worktrees.
  async function releaseRuns(comparison: Comparison) {
    for (const run of comparison.runs) {
      const chat = heldChat(run.conversationId);
      if (chat) await releaseConversation(chat.id, chat.settings.connectionId).catch(() => {});
    }
  }
  function markComparison(id: string, change: Partial<Comparison>) {
    workspace.comparisons = changedComparison(
      $state.snapshot(workspace.comparisons),
      id,
      () => change,
    );
    saveSettingsSoon();
  }
  function removeWorktreesOf(comparison: Comparison) {
    if (comparison.isolation !== 'worktree' || comparison.removed || !madeHere(comparison)) return;
    void removeComparisonWorktrees(comparison.id).catch((e) => {
      notice = `The comparison's worktrees were kept: ${String(e).replace(/^Error: /, '')}`;
    });
  }
  async function deleteComparisonRuns(comparison: Comparison, lead: string, session: number) {
    for (const run of comparison.runs) {
      if (run.conversationId === lead) continue;
      const chat = heldChat(run.conversationId);
      if (!chat) continue;
      const owned = runs[chat.id];
      const reply = chat.messages.find((m) => m.status === 'running');
      if (owned) stopping[chat.id] = true;
      const runId = owned ?? reply?.runId;
      if (runId)
        await cancelRun(runId, reply?.settings?.connectionId ?? chat.settings.connectionId, true);
      if (session !== workspaceSession) return;
      dropQueue(chat.id);
      await releaseConversation(chat.id, chat.settings.connectionId, true).catch(() => {});
      await cancelTitle(chat.id).catch(() => {});
      if (session !== workspaceSession) return;
      workspace.conversations = workspace.conversations.filter((c) => c.id !== chat.id);
      await persistChat(chat.id);
      forgetDraft(draftKey.chat(chat.id));
      forgetChat(chat.id);
    }
    workspace.comparisons = withoutComparison($state.snapshot(workspace.comparisons), comparison.id);
    delete comparisonRunOpen[comparison.id];
    saveSettingsSoon();
  }
  function archiveConversation(row: Conversation, fromSidebar = false) {
    // A comparison's row is its first run's chat read as the whole comparison: every run moves.
    const c = heldChat(row.id) ?? row;
    const comparison = comparisonsByChat.get(c.id);
    const chats = comparison
      ? comparison.runs.flatMap((run) => heldChat(run.conversationId) ?? [])
      : [c];
    // The chats their agents started go along.
    const moved = [
      ...chats,
      ...chats.flatMap((chat) => startedOf(chat.id).filter((started) => !started.archived)),
    ];
    if (!loaded || c.archived || moved.some(conversationRunning)) return;
    const open = moved.some((chat) => chat.id === activeId);
    // A chat started for another gives way to it.
    const host = conversationsById.get(startedPlaces.hosts.get(c.id) ?? '');
    const listed = startedRows(workspace.conversations, (id) => !hiddenChats.has(id)).hosts;
    const unfiltered = () =>
      groupConversations(
        workspace.conversations
          .filter((other) => !other.archived && !listed.has(other.id))
          .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt)),
        workspace.fleet,
        installation,
        [],
        [],
        Date.now(),
        pinsByChat,
        sidebarPlaces,
        sidebarUses,
      );
    const next = open
      ? (host ??
        nextActiveConversation(conversationGroups, c.id) ??
        (query ? nextActiveConversation(unfiltered(), c.id) : undefined))
      : undefined;
    for (const chat of moved) {
      chat.archived = true;
      chat.updatedAt = new Date().toISOString();
      holdContinue(chat);
      saveSoon(chat.id);
      // Closing a chat is the user's call, and it closes the chat's parked CLI process too.
      void closeConversation(chat.id, chat.settings.connectionId).catch(() => {});
    }
    if (!open) return;
    const shown = view,
      drawer = sidebarOpen;
    if (next) openConversation(next);
    else
      newChat(
        undefined,
        undefined,
        conversationLocation(c, workspace.fleet, installation),
        undefined,
        false,
      );
    if (fromSidebar) {
      view = shown;
      sidebarOpen = drawer;
    }
  }
  // The toolbar's Move to history, and its Snooze of an Active chat. The button leaves with the
  // chat, so focus continues in the next chat's composer, or at its actions menu on phones.
  function archiveOpenChat(snooze = false) {
    if (!active) return;
    if (snooze) snoozeConversation(active);
    else archiveConversation(active);
    void tick().then(() => {
      if (document.activeElement && document.activeElement !== document.body) return;
      if (mobile) document.querySelector<HTMLElement>('.mobile-actions-toggle')?.focus();
      else composerInput?.focus({ preventScroll: true });
    });
  }
  // A sidebar row's Move to history. A scratch chat has no history to move to, so the same
  // button discards it at once; the open one empties where it is. Keyboard focus moves on to the
  // row now in its place.
  function archiveRow(event: MouseEvent, c: Conversation | Scratch) {
    const control = event.currentTarget as HTMLElement;
    const rows = () => [
      ...(sidebarElement?.querySelectorAll<HTMLElement>(
        '#conversation-panel-active :is(.conversation-item, .scratch-item)',
      ) ?? []),
    ];
    const index = rows().indexOf(control.previousElementSibling as HTMLElement);
    const focused = document.activeElement === control,
      open = c.id === activeId;
    if ('messages' in c) {
      archiveConversation(c, true);
      if (!(heldChat(c.id) ?? c).archived) return;
    } else discardScratch(c.id);
    if (!focused) return;
    void tick().then(() => {
      const listed = rows();
      const row =
        (open && listed.find((r) => r.getAttribute('aria-current') === 'page')) ||
        listed[index] ||
        listed[index - 1];
      (
        row || sidebarElement?.querySelector<HTMLElement>('.conversation-tabs [aria-selected="true"]')
      )?.focus();
    });
  }
  // Snoozes a chat until the app starts again: an Active one moves to History as Move to history
  // moves it, and from the next start of the app it waits at the top of the sidebar.
  function snoozeConversation(c: Conversation, fromSidebar = false) {
    if (!loaded || conversationRunning(c)) return;
    if (!c.archived) archiveConversation(c, fromSidebar);
    if (!c.archived) return;
    // A History chat snoozed where it is is put away as much as one moved there.
    holdContinue(heldChat(c.id) ?? c);
    workspace.snoozes = withSnooze($state.snapshot(workspace.snoozes), c, heldChat);
    saveSettingsSoon();
  }
  function endSnooze(c: Conversation) {
    workspace.snoozes = withoutSnooze($state.snapshot(workspace.snoozes), c.id, heldChat);
    saveSettingsSoon();
  }
  // The toolbar's Snooze. An Active chat leaves for History; a History chat stays open with the
  // button pressed until its snooze ends.
  function toggleOpenSnooze() {
    if (!active) return;
    if (snoozeOf(active)) endSnooze(active);
    else if (active.archived) snoozeConversation(active);
    else archiveOpenChat(true);
  }
  // The context menu's Snooze and Cancel snooze. A chat that leaves Active gives keyboard focus
  // to the row now in its place.
  function snoozeFromMenu() {
    const c = menuConversation,
      trigger = conversationMenu?.trigger;
    if (!c || !trigger) return;
    const rows = () => [
      ...(sidebarElement?.querySelectorAll<HTMLElement>(
        '#conversation-panel-active :is(.conversation-item, .scratch-item)',
      ) ?? []),
    ];
    const index = rows().indexOf(trigger);
    closeConversationMenu();
    if (snoozeOf(c)) endSnooze(c);
    else snoozeConversation(c, true);
    void tick().then(() => {
      const listed = rows();
      (trigger.isConnected && trigger.getClientRects().length
        ? trigger
        : (listed[index] ??
          listed[index - 1] ??
          sidebarElement?.querySelector<HTMLElement>('.conversation-tabs [aria-selected="true"]'))
      )?.focus({ preventScroll: true });
    });
  }
  // The Open of a card atop Active, Snoozed or Limit reset, shows its chat where it is, in History,
  // and changes nothing else: the card stays, marked as the open chat, and so does the sidebar
  // (requested 2026-12-06: "it doesn't dismiss it ... just opens the chat and keep the snoozed card
  // there"). A message sent there brings the chat back to Active as usual, ending its snooze.
  function openCard(c: Conversation) {
    openConversation(c, { reveal: false });
    if (!mobile) void tick().then(() => composerInput?.focus({ preventScroll: true }));
  }
  // Snooze again and Close take the chat out of the list, so keyboard focus moves on to the chat
  // now in its place, or once none is left to the first Active chat, else the Active tab.
  function leaveSnoozed(event: MouseEvent, c: Conversation, again: boolean) {
    const focused = document.activeElement === event.currentTarget;
    const index = listedSnoozes.findIndex((due) => due.id === c.id);
    if (again) snoozeConversation(c, true);
    else endSnooze(c);
    if (focused) focusCard('.snoozed-list', index);
  }
  function focusCard(list: string, index: number) {
    void tick().then(() => {
      const items = [
        ...(sidebarElement?.querySelectorAll<HTMLElement>(`${list} .snoozed-chat`) ?? []),
      ];
      (
        (items[index] ?? items[index - 1])?.querySelector<HTMLElement>('button') ??
        sidebarElement?.querySelector<HTMLElement>(
          '#conversation-panel-active :is(.conversation-item, .scratch-item)',
        ) ??
        sidebarElement?.querySelector<HTMLElement>('.conversation-tabs [aria-selected="true"]')
      )?.focus();
    });
  }
  // A chat held for the user after a usage limit (src/lib/auto-continue.ts). Open shows it as the
  // Snoozed list's does; Continue sends it on as its plan would have, back to Active; Dismiss
  // leaves it in History with its plan off. An account that cannot answer now opens the chat
  // instead, its composer saying why.
  function continueHeld(c: Conversation) {
    const chat = heldChat(c.id);
    if (!chat || !heldUntil(chat)) return;
    if (!canSendQueued(chat)) return void openCard(chat);
    continueAfterLimit(chat);
    revealConversation(chat);
  }
  function dismissHeld(c: Conversation) {
    const chat = heldChat(c.id);
    const reply = chat && limitedReply(chat);
    if (!chat || !reply) return;
    cancelContinue(chat.id, reply.id);
    // Its card took the place of the snooze that brought it back.
    if (snoozeOf(chat) === 'due') endSnooze(chat);
  }
  // Continue and Dismiss take the chat out of the list, and keyboard focus moves on as from the
  // Snoozed list.
  function leaveReset(event: MouseEvent, c: Conversation, go: boolean) {
    const focused = document.activeElement === event.currentTarget;
    const index = listedResets.findIndex((reset) => reset.id === c.id);
    if (go) continueHeld(c);
    else dismissHeld(c);
    if (focused && !listedResets.some((reset) => reset.id === c.id))
      focusCard('.reset-chats', index);
  }
  // Pins a chat to the top of the tab it is in, Active or History, or unpins it. Its place in
  // Active or History stays as it is.
  function togglePin(c: Conversation) {
    if (!loaded) return;
    const pins = $state.snapshot(workspace.pins);
    workspace.pins = pinsByChat.has(c.id) ? withoutPin(pins, c.id) : withPin(pins, c.id);
    // A chat pinned anew leads the pinned chats, wherever it was placed among them before.
    if (sidebarPlaces.pinned.has(c.id))
      workspace.sidebarOrder = withoutRanks($state.snapshot(workspace.sidebarOrder), 'pinned', [
        c.id,
      ]);
    saveSettingsSoon();
  }
  // The context menu's Pin and Unpin. The row moves between the pinned chats and its folder, and
  // keyboard focus follows it, into view when the keyboard chose it.
  function pinFromMenu(event: MouseEvent) {
    const c = menuConversation,
      trigger = conversationMenu?.trigger;
    if (!c || !trigger) return;
    const keyboard = event.detail === 0;
    closeConversationMenu();
    togglePin(c);
    void tick().then(() =>
      (
        sidebarElement?.querySelector<HTMLElement>(
          `.conversation-item[data-conversation="${c.id}"]`,
        ) ??
        (trigger.isConnected && trigger.getClientRects().length ? trigger : undefined) ??
        sidebarElement?.querySelector<HTMLElement>('.conversation-tabs [aria-selected="true"]')
      )?.focus({ preventScroll: !keyboard }),
    );
  }
  // Chats, folders and computers moved by hand keep the order their list now shows, on every
  // device. A search shows only part of each list, so nothing moves while searching.
  const reorderable = () => loaded && !query;
  function reorder(list: OrderList, to: number, { focus, keyboard }: MoveOptions) {
    if (!reorderable()) return;
    const id = list.ids[list.index];
    workspace.sidebarOrder = withMove(
      $state.snapshot(workspace.sidebarOrder),
      list.space,
      list.ids,
      id,
      to,
    );
    saveSettingsSoon();
    if (focus) void tick().then(() => focusItem(list.container, id, !keyboard));
  }
  function pressToMove(event: PointerEvent) {
    if (reorderable()) pressToReorder(event, reorder);
  }
  function keyToMove(event: KeyboardEvent) {
    if (reorderable()) keyToReorder(event, reorder);
  }
  // On touch screens, where nothing is dragged, a menu moves its item one place.
  function menuMoves(list: OrderList | undefined, close: () => void) {
    if (!list) return {};
    const by = (step: number) => (event: MouseEvent) => {
      close();
      reorder(list, list.index + step, { focus: true, keyboard: event.detail === 0 });
    };
    return {
      ...(list.index > 0 ? { moveUp: by(-1) } : {}),
      ...(list.index < list.ids.length - 1 ? { moveDown: by(1) } : {}),
    };
  }
  // Chats the Claude Code and Codex CLIs saved on this computer, imported into History.
  let importOpen = $state(false);
  function openReservations() {
    if (!desktop()) {
      notice = 'Each computer keeps its reservations in its desktop app.';
      return;
    }
    reservationsOpen = true;
  }
  function openImport() {
    if (!desktop()) {
      notice = 'Import chats in the desktop app on the computer that has them.';
      return;
    }
    importOpen = true;
  }
  async function saveImported(conversation: Conversation) {
    const session = workspaceSession;
    if (!loaded) throw new Error('The workspace is still loading.');
    // An imported chat continues here as a new one does, with its agent's auto-compaction size.
    conversation.settings = withStartingSize(conversation.settings, workspace.autoCompactDefaults);
    workspace.conversations.push(entering(conversation));
    holding(workspace.conversations.at(-1)!, conversation);
    try {
      await persistChat(conversation.id);
    } catch (error) {
      if (session === workspaceSession)
        workspace.conversations = workspace.conversations.filter((c) => c.id !== conversation.id);
      throw error;
    }
    if (session !== workspaceSession)
      throw new Error('The workspace changed while this chat was imported.');
  }
  function openImported(id: string) {
    const conversation = workspace.conversations.find((c) => c.id === id);
    if (!conversation) return;
    importOpen = false;
    query = '';
    openConversation(conversation);
  }
  // Another chat opens as the reader left it in this window (`showPlace`), or at its end when
  // `latest`, as from an alert about it. The sidebar shows its tab and folder unless `reveal` is
  // false, as for a card atop Active.
  function openConversation(c: Conversation, { latest = false, reveal = true } = {}) {
    const compared = comparisonsByChat.get(c.id);
    if (compared && leadChat(compared) === c.id) delete comparisonRunOpen[compared.id];
    if (latest) recalled(recalls.get(c.id), 'chat').set('place', undefined);
    delete finishedChats[c.id];
    templatesOpen = false;
    sidebarOpen = false;
    locationGeneration++;
    folderBrowserOpen = false;
    // A workflow's chat opens from its graph and keeps the sidebar where it is.
    if (reveal && !hiddenChats.has(c.id)) revealConversation(c);
    locationPending = false;
    activeId = c.id;
    // A chat opens with a phone's composer at rest, however it was opened, unless its field is
    // being written in. Wider windows, where it never rests, keep it as it was.
    if (mobile && document.activeElement !== composerInput) composerOpen = false;
    switchDraft(draftKey.chat(c.id));
    editorOpen = false;
    contextOpen = false;
    timeReportOpen = null;
    view = 'chat';
    void scrollToEnd();
  }
  // Returns to a scratch chat with the computer, folder and settings chosen for it.
  function openScratch(scratch: Scratch, focus = true) {
    if (!loaded || selectingLocation) return;
    templatesOpen = false;
    sidebarOpen = false;
    folderBrowserOpen = false;
    editorOpen = false;
    contextOpen = false;
    timeReportOpen = null;
    view = 'chat';
    if (!activeId && scratchId === scratch.id) return;
    locationGeneration++;
    if (!scratch.workflow) conversationScope = 'active';
    locationPending = false;
    const location = scratchLocation(workspace.fleet, scratch);
    const available = !!location && !!locationExecutionEnvironment(workspace.fleet, location);
    draftLocation = location && { ...location };
    draftComputerId = location ? locationComputerId(location) : scratch.computerId;
    const settings =
      $state.snapshot(scratch.settings) ??
      settingsFor(workspace.preferences, undefined, workspace.autoCompactDefaults);
    if (!location) delete settings.connectionId;
    draftSettings =
      !available ||
      locationConnections(workspace.fleet, location).some((c) => c.id === settings.connectionId)
        ? settings
        : settingsAtLocation(settings, location);
    draftBalanced = !!scratch.balanced;
    draftBranch = scratch.branch;
    draftLastBranch = $state.snapshot(scratch.lastBranch);
    draftWorktree = scratch.worktree;
    activeId = null;
    scratchId = scratch.id;
    switchDraft(draftKey.scratch(scratch.id));
    if (focus) void tick().then(() => composerInput?.focus());
    if (!available) return;
    const connections = workspace.fleet.connections.length;
    ensureLocationConnections(workspace.fleet, location, loginIdentities());
    if (workspace.fleet.connections.length !== connections) saveSettingsSoon();
    void refreshConnections(location, true).catch((e) => {
      notice = String(e);
    });
  }
  async function forkChat(id: string, messageId?: string) {
    if (!loaded || forking || deleting || imagesLoading) return;
    const source = workspace.conversations.find((c) => c.id === id);
    if (!source) return;
    const session = workspaceSession;
    const selected = activeId;
    const selectedView = view;
    let fork: Conversation | undefined;
    forking = true;
    closeConversationMenu();
    try {
      notice = '';
      let copy: Conversation = detached(source);
      // A light Viewer holds the source without its recorded work, which the fork copies, and so
      // does a desktop window, for the messages whose work it left to the chat's file.
      const kept = [...messageIds([copy])].filter((message) => keptWork.has(message));
      if (holdsLightChats() || kept.length) {
        const [whole] = await readWholeChats([id]);
        if (session !== workspaceSession) return;
        if (whole && kept.length) copy = withSavedWork(copy, kept, whole);
        else if (whole) {
          const found = messagesById([whole]);
          copy = restoreChat(copy, (m) => found.get(m));
        }
      }
      fork = forkConversation(copy, messageId);
      workspace.conversations.unshift(entering(fork));
      holding(workspace.conversations[0], fork);
      // Its work goes out whole once, then it lets that work go like any other chat.
      holdWork(fork.id);
      await persistChat(fork.id);
      if (session !== workspaceSession) return;
      query = '';
      revealConversation(fork);
      // Navigation or a blank draft may have changed while saving. Do not
      // replace that selection or move an unrelated draft into the new chat.
      if (
        activeId !== selected || view !== selectedView || imagesLoading ||
        (!activeId && (prompt || attachedImages.length))
      ) {
        notice = `“${fork.title}” created in Active.`;
        return;
      }
      // The source chat keeps its draft for when it is reopened.
      openConversation(fork);
      await tick();
      composerInput?.focus();
    } catch (error) {
      if (session !== workspaceSession) return;
      if (fork) workspace.conversations = workspace.conversations.filter((c) => c.id !== fork!.id);
      notice = `Could not fork conversation: ${String(error)}`;
    } finally {
      if (session === workspaceSession) forking = false;
    }
  }
  /**
   * When the chat goes on after the usage limit that stopped its last reply, for that card, or
   * when its limit resets, for a chat held for the user, who then continues or dismisses it.
   */
  function continuationOf(conversation: Conversation, reply: Message) {
    const held = heldUntil(conversation);
    if (held)
      return readOnlyChat
        ? undefined
        : {
            at: held,
            held: true,
            resume: () => continueHeld(conversation),
            cancel: () => dismissHeld(conversation),
          };
    const at = waitingPlan(conversation);
    return at
      ? {
          at,
          ...(readOnlyChat ? {} : { cancel: () => cancelContinue(conversation.id, reply.id) }),
        }
      : undefined;
  }
  function revealConversation(c: Conversation) {
    // A chat listed under another's row shows there, unfolded.
    const host = conversationsById.get(startedPlaces.hosts.get(c.id) ?? '');
    if (host) {
      foldSubchats(`chat:${host.id}`, false);
      revealConversation(host);
      return;
    }
    conversationScope = c.archived ? 'history' : 'active';
    const location = conversationLocation(c, workspace.fleet, installation);
    // Active lists chats by computer, History by the app session they were last used in.
    const sectionKey = `${conversationScope}/${
      c.archived
        ? historySectionId(c, sessionTimeline(workspace.appSessions))
        : location
          ? locationComputerId(location)
          : 'unassigned'
    }`;
    collapsedGroups[sectionKey] = false;
    collapsedGroups[`${sectionKey}/${location ? locationKey(location) : 'unassigned'}`] = false;
  }
  async function conversationTabKey(event: KeyboardEvent) {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const tablist = (event.currentTarget as HTMLElement).parentElement;
    const scopes = ['active', 'history', 'screens'] as const;
    const index = Math.max(0, scopes.indexOf(conversationScope as (typeof scopes)[number]));
    conversationScope =
      event.key === 'Home'
        ? 'active'
        : event.key === 'End'
          ? 'screens'
          : scopes[(index + (event.key === 'ArrowLeft' ? scopes.length - 1 : 1)) % scopes.length];
    await tick();
    tablist?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
  }
  /** `live` marks an update of a running reply, whose activity can fold into less space. */
  async function scrollToEnd(live = false) {
    await tick();
    if (chatScroll && showAnswer(chatScroll)) return;
    if (nearBottom && chatScroll) {
      const height = chatColumn?.getBoundingClientRect().height ?? 0;
      if (height >= followedHeight)
        // New content fills any held space before the chat follows it.
        virtualSpace?.trim();
      // Finished calls folded into their groups: space keeps the chat in place until new
      // content fills it, instead of pulling everything down.
      else if (live) virtualSpace?.pad(followedHeight - height);
      // The conversation now ends elsewhere, as when a reply's activity becomes Work history.
      else virtualSpace?.clear();
      stickToEnd(chatScroll);
      followedHeight = height;
    }
  }
  // Changes to the open chat that arrive through the relay, such as a reply another computer
  // runs, are followed like a reply running here.
  function followReceived() {
    const open = workspace.conversations.find((c) => c.id === activeId);
    if (open) void scrollToEnd(conversationRunning(open));
  }
  function conversationRunning(conversation: Conversation) {
    return (
      !!runs[conversation.id] || conversation.messages.some((m) => m.status === 'running')
    );
  }
  function closeConversationMenu(restoreFocus = false) {
    const trigger = conversationMenu?.trigger;
    conversationMenu = null;
    if (restoreFocus) void tick().then(() => trigger?.focus({ preventScroll: true }));
  }
  // The actions of a sidebar row: a conversation, or a scratch chat when `scratch` is set.
  function openConversationMenu(event: MouseEvent | KeyboardEvent, id: string, scratch = false) {
    event.preventDefault();
    cancelTouchMenu();
    const touch = 'pointerType' in event && event.pointerType === 'touch';
    if (touch) longPressedConversation = id;
    const trigger = event.currentTarget as HTMLButtonElement;
    const bounds = trigger.getBoundingClientRect();
    const pointer = 'clientX' in event && (event.clientX !== 0 || event.clientY !== 0);
    conversationMenu = {
      id,
      ...(scratch ? { scratch } : touch ? touchOrder(trigger) : {}),
      trigger,
      x: pointer ? event.clientX : bounds.left + 12,
      y: pointer ? event.clientY : bounds.bottom,
    };
  }
  function cancelTouchMenu() {
    clearTimeout(touchMenuTimer);
    touchMenuOrigin = undefined;
  }
  function moveTouchMenu(event: PointerEvent) {
    if (
      touchMenuOrigin &&
      Math.hypot(event.clientX - touchMenuOrigin.x, event.clientY - touchMenuOrigin.y) > 8
    )
      cancelTouchMenu();
  }
  function startTouchMenu(event: PointerEvent, id: string, scratch = false) {
    cancelTouchMenu();
    longPressedConversation = undefined;
    if (event.pointerType !== 'touch') return;
    const trigger = event.currentTarget as HTMLButtonElement;
    const x = event.clientX,
      y = event.clientY;
    touchMenuOrigin = { x, y };
    touchMenuTimer = setTimeout(() => {
      touchMenuOrigin = undefined;
      if (!trigger.isConnected || !trigger.getClientRects().length) return;
      longPressedConversation = id;
      conversationMenu = { id, ...(scratch ? { scratch } : touchOrder(trigger)), trigger, x, y };
    }, 500);
  }
  // The list a menu opened by a touch moves its chat, folder or computer in, when it can move.
  function touchOrder(trigger: HTMLElement): { order?: OrderList } {
    const order = reorderable() ? orderList(trigger) : undefined;
    return order && order.ids.length > 1 ? { order } : {};
  }
  function closeHeadingMenu(restoreFocus = false) {
    const trigger = headingMenu?.trigger;
    headingMenu = null;
    if (restoreFocus) void tick().then(() => trigger?.focus({ preventScroll: true }));
  }
  function showHeadingMenu(trigger: HTMLButtonElement, name: string, x: number, y: number) {
    if (!trigger.isConnected || !trigger.getClientRects().length) return;
    const { order } = touchOrder(trigger);
    if (!order) return;
    longPressedHeading = trigger;
    headingMenu = { name, trigger, x, y, order };
  }
  // A folder's or computer's heading: pressed with the mouse or a pen and moved, it drags its
  // group; held on a touch screen, it opens a menu that moves it; Alt with an arrow moves it.
  const headingHandlers = (name: string) => ({
    onpointerdown: (event: PointerEvent) => {
      cancelTouchMenu();
      longPressedHeading = undefined;
      if (event.pointerType !== 'touch') return pressToMove(event);
      const trigger = event.currentTarget as HTMLButtonElement;
      const x = event.clientX,
        y = event.clientY;
      touchMenuOrigin = { x, y };
      touchMenuTimer = setTimeout(() => {
        touchMenuOrigin = undefined;
        showHeadingMenu(trigger, name, x, y);
      }, 500);
    },
    onpointermove: moveTouchMenu,
    onpointerup: cancelTouchMenu,
    onpointercancel: cancelTouchMenu,
    oncontextmenu: (event: MouseEvent) => {
      if (!('pointerType' in event) || event.pointerType !== 'touch') return;
      event.preventDefault();
      cancelTouchMenu();
      showHeadingMenu(event.currentTarget as HTMLButtonElement, name, event.clientX, event.clientY);
    },
    onkeydown: keyToMove,
  });
  // The tap ending a touch that opened a heading's menu leaves its group folded as it was.
  function heldHeading(event: MouseEvent) {
    if (longPressedHeading !== event.currentTarget) return false;
    longPressedHeading = undefined;
    return true;
  }
  function requestConversationDeletion() {
    if (!conversationMenu || !menuConversation || deleting) return;
    deletionError = '';
    deletion = {
      type: 'conversation',
      id: menuConversation.id,
      name: menuConversation.title,
      trigger: conversationMenu.trigger,
    };
    void readDeletionWork(menuConversation);
    closeConversationMenu();
  }
  /** Asks what goes with the worktree of a chat that is deleted, where one goes: its computer may not say. */
  function heldWith(chat: Conversation): (() => Promise<HeldWork | undefined>) | undefined {
    const { id, worktree, location } = chat;
    if (!worktree?.id || !location) return;
    // It stays while a chat that is not deleted with this one works in it.
    const gone = new Set([id, ...deletedWith(chat).map((c) => c.id)]);
    if (worktreeChats(worktree.id).some((c) => !gone.has(c.id))) return;
    const { id: own } = worktree;
    return () => inspectWorktree(location.environmentId, own).catch(() => undefined);
  }
  async function readDeletionWork(chat: Conversation) {
    const { id } = chat;
    deletionWork = null;
    const read = heldWith(chat);
    if (!read) return;
    deletionWork = { chat: id };
    const held = await read();
    if (deletion?.id === id) deletionWork = { chat: id, ...(held ? { held } : { unknown: true }) };
  }
  function requestScratchDiscard() {
    if (!conversationMenu || !menuScratch || deleting) return;
    deletionError = '';
    deletion = {
      type: 'draft',
      id: menuScratch.id,
      name: menuScratch.title,
      trigger: conversationMenu.trigger,
    };
    closeConversationMenu();
  }
  // Discarding the open scratch chat empties it, which also takes it out of the sidebar.
  function discardScratch(id: string) {
    delete starting[id];
    if (activeId || scratchId !== id) {
      dropScratch(draftKey.scratch(id));
      return;
    }
    clearImages();
    applyComposer(undefined);
    keepDraft(composerContent());
  }
  function focusDeletionDialog(node: HTMLElement) {
    const trigger = deletion?.trigger;
    node.querySelector<HTMLButtonElement>('button')?.focus();
    return {
      destroy() {
        void tick().then(() => {
          if (trigger?.isConnected && trigger.getClientRects().length)
            trigger.focus({ preventScroll: true });
          else if (mobile && sidebarOpen)
            sidebarElement
              ?.querySelector<HTMLElement>('.conversation-tabs [aria-selected="true"]')
              ?.focus();
          else composerInput?.focus();
        });
      },
    };
  }
  /** The chats that go with one that is deleted: those agents started for it, or for its runs. */
  const deletedWith = (c: Conversation) =>
    (comparisonsByChat.get(c.id)?.runs.map((run) => run.conversationId) ?? [c.id]).flatMap(
      startedOf,
    );
  /** Forgets where the lists had deleted chats: their snoozes, pins and places. */
  function forgetPlaces(ids: string[]) {
    for (const id of ids) {
      if (snoozesByChat.has(id)) {
        workspace.snoozes = withoutSnooze($state.snapshot(workspace.snoozes), id, heldChat);
        marks.meta();
      }
      if (pinsByChat.has(id)) {
        workspace.pins = withoutPin($state.snapshot(workspace.pins), id);
        marks.meta();
      }
      if (sidebarPlaces.chats.has(id) || sidebarPlaces.pinned.has(id)) {
        const order = withoutRanks($state.snapshot(workspace.sidebarOrder), 'chats', [id]);
        workspace.sidebarOrder = withoutRanks(order, 'pinned', [id]);
        marks.meta();
      }
    }
  }
  async function remove() {
    if (deletion?.type === 'draft' && !deleting) {
      discardScratch(deletion.id);
      deletion = null;
      return;
    }
    if (!deletion || !deletingConversation || deleting) return;
    const session = workspaceSession;
    const target = deletingConversation;
    const ownedRun = runs[target.id];
    const reply = target.messages.find((m) => m.status === 'running');
    const runId = ownedRun ?? reply?.runId;
    deleting = true;
    deletionError = '';
    // What its worktree holds was shown; work done there since then keeps it.
    let held = deletionWork?.chat === target.id ? deletionWork.held : undefined;
    const compared = comparisonsByChat.get(target.id);
    const started = deletedWith(target);
    try {
      // No reply works there any more as its worktree is looked at once more, and nothing is deleted
      // before that. Where it holds anything but what was told, that is asked about first.
      for (const c of started) {
        const own = c.messages.find((m) => m.status === 'running');
        const account = own?.settings?.connectionId ?? c.settings.connectionId;
        if (own?.runId) await cancelRun(own.runId, account, true).catch(() => {});
      }
      if (session !== workspaceSession) return;
      if (ownedRun) stopping[target.id] = true;
      if (runId)
        await cancelRun(runId, reply?.settings?.connectionId ?? target.settings.connectionId, true);
      if (session !== workspaceSession) return;
      const looks = heldWith(target);
      // The programs an agent left at work there end with its CLI.
      for (const c of looks ? [...started, target] : [])
        await releaseChatProcess(c.id, c.settings.connectionId).catch(() => {});
      if (session !== workspaceSession) return;
      const now = await looks?.();
      if (session !== workspaceSession) return;
      const isMore = !!now && !!lostWork(now) && !(held && sameWork(now, held));
      if (isMore && !(deletionWork?.chat === target.id && deletionWork.again)) {
        deletionWork = { chat: target.id, held: now, again: true };
        deletionError = 'Its worktree holds more than when you were asked.';
        return;
      }
      // What nobody was told of keeps the worktree.
      if (!isMore) held = now ?? held;
      // The chats agents started for it go first.
      if (started.length) {
        forgetPlaces(started.map((c) => c.id));
        await deleteChats(
          started.map((c) => c.id),
          false,
        );
      }
      if (session !== workspaceSession) return;
      // A comparison goes whole: its other runs first, its first run's chat below.
      if (compared) await deleteComparisonRuns(compared, target.id, session);
      if (session !== workspaceSession) return;
      dropQueue(target.id);
      await releaseConversation(target.id, target.settings.connectionId, true).catch(() => {});
      if (session !== workspaceSession) return;
      await cancelTitle(target.id).catch(() => {});
      if (session !== workspaceSession) return;
      workspace.conversations = workspace.conversations.filter((c) => c.id !== target.id);
      // Its snooze and its pin go with it.
      forgetPlaces([target.id]);
      // The saved order leaves it out, and a sync sees it gone from the baseline.
      await persistChat(target.id);
      if (session !== workspaceSession) return;
      // Its worktrees go with it, once no CLI of its runs holds them.
      if (compared) removeWorktreesOf(compared);
      void dropWorktree(target, held).catch((e) => {
        if (session === workspaceSession)
          notice = `The worktree of “${target.title}” was kept: ${String(e).replace(/^Error: /, '')}`;
      });
      // Its unsent draft and its panels are deleted with the conversation.
      forgetDraft(draftKey.chat(target.id));
      rewoundDrafts.delete(target.id);
      forgetChat(target.id);
      if (activeId === target.id || started.some((c) => c.id === activeId)) {
        composerDraftKey = '';
        newChat();
      }
      deletion = null;
    } catch (e) {
      if (session !== workspaceSession) return;
      if (!workspace.conversations.some((c) => c.id === target.id))
        workspace.conversations.unshift(target);
      deletionError = `Could not delete this conversation: ${String(e)}`;
      if (ownedRun && runs[target.id] === ownedRun) delete stopping[target.id];
    } finally {
      if (session === workspaceSession) deleting = false;
    }
  }
  function clearImages() {
    imageDragDepth = 0;
    attachmentGeneration++;
    attachedImages = [];
    attachmentError = '';
    imagesLoading = false;
  }
  function currentDraftKey() {
    if (activeId) return draftKey.chat(activeId);
    return scratchId ? draftKey.scratch(scratchId) : '';
  }
  function composerContent(): DraftContent {
    return {
      text: prompt,
      images: $state.snapshot(attachedImages),
      mentions: $state.snapshot(draftMentions),
      staleMentions: $state.snapshot(staleMentionTokens),
      mentionScope: mentionSelection,
    };
  }
  function applyComposer(draft?: DraftContent) {
    prompt = draft?.text ?? '';
    attachedImages = [...(draft?.images ?? [])];
    draftMentions = draft?.mentions.map((m) => ({ ...m })) ?? [];
    staleMentionTokens = [...(draft?.staleMentions ?? [])];
    // Restored mentions stay selected only while their chat, account, and folder still match.
    if (draft?.mentions.length) mentionSelection = draft.mentionScope;
  }
  function keepDraft(content: DraftContent) {
    const key = composerDraftKey;
    if (!key) return;
    const previous = drafts.get(key);
    if (!hasDraft(content)) {
      if (previous) forgetDraft(key);
    } else if (!previous || !sameDraft(previous, content)) putDraft(key, content);
    // A scratch chat is listed in the sidebar by its first line while it has content.
    const scratch = scratchFor(key);
    if (!scratch) return;
    const title = scratchTitle(content),
      filled = hasDraft(content);
    if (scratch.title !== title) scratch.title = title;
    if (scratch.filled !== filled) scratch.filled = filled;
  }
  function putDraft(key: string, content: DraftContent) {
    const updatedAt = changeTime(key);
    drafts.set(key, { ...content, updatedAt });
    draftChanged(key, updatedAt);
  }
  function forgetDraft(key: string) {
    const at = changeTime(key);
    if (!drafts.delete(key)) return;
    if (sharedDraft(key)) clearedDrafts.set(key, at);
    draftChanged(key, at);
  }
  // A change made here comes after all this device knows of a draft, whatever its clock says.
  function changeTime(key: string) {
    return nextStamp(knownAt(drafts.get(key), clearedDrafts.get(key)));
  }
  function draftChanged(key: string, at: number) {
    saveDraftSoon(key, at);
    draftExchange.change(key, at);
  }
  function saveDraftSoon(key: string, at: number) {
    changedDrafts.set(key, Math.max(changedDrafts.get(key) ?? at, at));
    // Save a few times a second even while typing continues, so closing loses little.
    if (draftsReady) draftTimer ??= setTimeout(() => void saveDraftsNow(), 300);
  }
  function scratchFor(key: string) {
    const id = scratchIdOf(key);
    return id === undefined ? undefined : scratches.find((s) => s.id === id);
  }
  // A saved scratch chat is saved again when its computer, folder, start or settings change.
  function placeScratch(id: string, place: Omit<SavedScratch, 'createdAt'>) {
    const scratch = scratches.find((s) => s.id === id);
    if (
      !scratch ||
      (scratch.computerId === place.computerId &&
        scratch.branch === place.branch &&
        scratch.worktree === place.worktree &&
        JSON.stringify(scratch.lastBranch) === JSON.stringify(place.lastBranch) &&
        JSON.stringify(scratch.location) === JSON.stringify(place.location) &&
        JSON.stringify(scratch.settings) === JSON.stringify(place.settings))
    )
      return;
    scratch.computerId = place.computerId;
    scratch.location = place.location;
    scratch.settings = place.settings;
    scratch.branch = place.branch;
    scratch.lastBranch = place.lastBranch;
    scratch.worktree = place.worktree;
    const key = draftKey.scratch(id);
    const draft = drafts.get(key);
    if (draft) putDraft(key, draft);
  }
  // What a scratch chat's saved draft records besides its text.
  function scratchPlace(key: string): SavedScratch | undefined {
    const scratch = scratchFor(key);
    if (!scratch) return;
    const { computerId, location, settings, createdAt, branch, lastBranch, worktree, workflow } =
      $state.snapshot(scratch);
    return {
      computerId,
      ...(location ? { location } : {}),
      ...(settings ? { settings } : {}),
      createdAt,
      ...(branch ? { branch } : {}),
      ...(lastBranch ? { lastBranch } : {}),
      ...(worktree === undefined ? {} : { worktree }),
      ...(workflow ? { workflow } : {}),
    };
  }
  // A new session continues the scratch chat edited last, until another chat opens or text is
  // typed. The view stays, so a workspace loaded from Connections does not leave it.
  function continueScratch() {
    let latest: Scratch | undefined;
    let at = -1;
    for (const scratch of scratches) {
      // Workflow chats wait under Workflows.
      if (scratch.workflow) continue;
      const updatedAt = drafts.get(draftKey.scratch(scratch.id))?.updatedAt ?? -1;
      if (updatedAt > at) {
        latest = scratch;
        at = updatedAt;
      }
    }
    if (!latest || activeId || hasDraft(composerContent())) return false;
    const shown = view;
    openScratch(latest, false);
    view = shown;
    return true;
  }
  // Removes a scratch chat that was sent or discarded or, when `left`, one left without content.
  function dropScratch(key: string, left = false) {
    const id = scratchIdOf(key);
    if (id === undefined || (left && hasDraft(drafts.get(key)))) return;
    forgetDraft(key);
    balanceSettled.delete(id);
    const index = scratches.findIndex((s) => s.id === id);
    if (index >= 0) scratches.splice(index, 1);
  }
  // Opening another chat or scratch chat keeps the current draft for its return.
  function switchDraft(key: string) {
    keepDraft(composerContent());
    const left = composerDraftKey;
    composerDraftKey = key;
    if (left !== key) dropScratch(left, true);
    clearImages();
    applyComposer(drafts.get(key));
  }
  // `/new` moves the rest of the command into the new scratch chat.
  function carryDraft(from: string, carried: DraftContent) {
    forgetDraft(from);
    dropScratch(from);
    applyComposer(carried);
    keepDraft(carried);
  }
  function resetDrafts() {
    clearTimeout(draftTimer);
    draftTimer = undefined;
    drafts.clear();
    changedDrafts.clear();
    clearedDrafts.clear();
    draftExchange.reset();
    rewoundDrafts.clear();
    composerDraftKey = '';
    draftsReady = false;
    draftSaveFailed = false;
    scratches = [];
    scratchId = '';
    balanceSettled.clear();
  }
  async function loadSavedDrafts() {
    const session = workspaceSession;
    const scope = workspaceStorageScope();
    if (!scope) return;
    let saved = new Map<string, SavedDraft>();
    let cleared = new Map<string, ClearedDraft>();
    try {
      const value = await loadDrafts(scope);
      saved = readSavedDrafts(value);
      cleared = readClearedDrafts(value);
    } catch (error) {
      notice = `Saved drafts could not be read on this device. ${String(error).replace(/^Error: /, '')}`;
    }
    if (session !== workspaceSession || scope !== workspaceStorageScope()) return;
    for (const [key, { updatedAt }] of cleared) clearedDrafts.set(key, updatedAt);
    draftExchange.restore(saved.values(), cleared.values());
    for (const [key, draft] of saved) {
      if (key.startsWith('chat:')) {
        if (!drafts.has(key)) drafts.set(key, restoredDraft(draft));
        continue;
      }
      const scratch = savedScratch(draft);
      if (!scratch || scratches.some((s) => s.id === scratch.id)) continue;
      const next = draftKey.scratch(scratch.id);
      // An earlier release's new-chat draft for a folder or computer becomes a scratch chat.
      if (next !== key) {
        draftChanged(key, Date.now());
        draftChanged(next, draft.updatedAt);
      }
      drafts.set(next, restoredDraft(draft));
      scratches.push({
        ...scratch,
        title: scratchTitle(restoredDraft(draft)),
        filled: true,
      });
    }
    draftsReady = true;
    if (loaded) continueScratch();
    if (changedDrafts.size) void saveDraftsNow();
    void draftExchange.run();
  }
  async function saveDraftsNow(): Promise<void> {
    clearTimeout(draftTimer);
    draftTimer = undefined;
    if (draftsReady && changedDrafts.size) saveChangedDrafts();
    await draftsKept;
  }
  function saveChangedDrafts() {
    const changes = new Map<string, DraftChange>();
    const images: DraftImage[] = [];
    for (const [key, at] of changedDrafts) {
      const draft = savedDraft(key, drafts.get(key), scratchPlace(key));
      images.push(...(drafts.get(key)?.images ?? []));
      // With the version of it the relay was last known to hold.
      const agreed = draftExchange.agreed(key);
      const shared = agreed?.updatedAt;
      const sharedImages = agreed?.images?.length ? agreed.images : undefined;
      changes.set(
        key,
        draft ? { at: draft.updatedAt, draft: { ...draft, shared, sharedImages } } : { at, shared },
      );
    }
    changedDrafts.clear();
    const session = workspaceSession;
    const scope = workspaceStorageScope();
    draftSaves = draftSaves
      .catch(() => {})
      .then(async () => {
        if (session !== workspaceSession) return;
        let saved: Map<string, SavedDraft>;
        let cleared: Map<string, ClearedDraft>;
        try {
          const value = await loadDrafts(scope);
          saved = readSavedDrafts(value);
          cleared = readClearedDrafts(value);
        } catch {
          // Without a readable saved copy, this window's drafts are the best copy to keep.
          saved = new Map(
            [...drafts].flatMap(([key, draft]) => {
              const value = savedDraft(key, draft, scratchPlace(key));
              return value ? [[key, value] as const] : [];
            }),
          );
          cleared = new Map([...clearedDrafts].map(([key, updatedAt]) => [key, { key, updatedAt }]));
        }
        await saveDrafts(mergeSavedDrafts(saved, changes, cleared), scope);
      });
    // The images follow the drafts that name them, and no later save waits for one.
    const kept = draftSaves
      .then(() => keepDraftImages(images, scope))
      .then(
        () => {
          draftSaveFailed = false;
        },
        (error) => {
          if (session !== workspaceSession) return;
          for (const [key, change] of changes)
            if (!changedDrafts.has(key)) changedDrafts.set(key, change.at);
          if (!draftSaveFailed)
            notice = `Unsent drafts could not be saved on this device. ${String(error).replace(/^Error: /, '')}`;
          draftSaveFailed = true;
        },
      );
    draftsKept = Promise.all([draftsKept, kept]);
  }
  // A draft as the other devices get it: what this one saves of it, or when it was cleared.
  function draftEntry(key: string): DraftEntry | undefined {
    const draft = drafts.get(key);
    const saved = savedDraft(key, draft, scratchPlace(key));
    if (saved) return saved;
    const at = knownAt(draft, clearedDrafts.get(key));
    return at < 0 ? undefined : { key, updatedAt: at, cleared: true };
  }
  /**
   * Shows a draft as another device left it, or `merged` with what was written and attached here. A
   * new chat open here keeps the computer, folder and settings chosen here.
   */
  function takeDraft(entry: DraftEntry, { text, images, updatedAt, merged }: TakenDraft) {
    const { key } = entry;
    const open = key === composerDraftKey;
    const local = drafts.get(key);
    const theirs = 'cleared' in entry ? undefined : restoredDraft(entry);
    const base = (merged && local) || theirs;
    // Mentions chosen under another account or folder, or for the other of two texts, are chosen
    // again, as when a chat opens.
    const mentions = open && base?.mentionScope !== mentionSelection ? [] : (base?.mentions ?? []);
    const again = [base, theirs]
      .flatMap((draft) => draft?.mentions ?? [])
      .filter((m) => !mentions.some((chosen) => chosen.token === m.token));
    let content: DraftContent = {
      text,
      // Those attached here with their bytes.
      images: images.map((image) => local?.images.find((i) => i.id === image.id) ?? image),
      mentions,
      staleMentions: [...(base?.staleMentions ?? []), ...again.map((m) => m.token)],
      mentionScope: base?.mentionScope ?? '',
    };
    if (open) {
      applyComposer(content);
      // As the composer holds it, which its own look at it then finds unchanged.
      content = composerContent();
    }
    if (hasDraft(content)) {
      drafts.set(key, { ...content, updatedAt });
      clearedDrafts.delete(key);
    } else {
      drafts.delete(key);
      clearedDrafts.set(key, updatedAt);
    }
    saveDraftSoon(key, updatedAt);
    // A scratch chat's row follows; the composer sees to the open one's.
    const id = scratchIdOf(key);
    if (id === undefined || open) return;
    const index = scratches.findIndex((s) => s.id === id);
    const place = 'cleared' in entry ? undefined : savedScratch(entry);
    const row = { title: scratchTitle(content), filled: true };
    if (!hasDraft(content)) {
      if (index >= 0) scratches.splice(index, 1);
      balanceSettled.delete(id);
    } else if (index < 0) {
      if (place) scratches.push({ ...place, ...row });
    } else if (place && !merged)
      scratches[index] = { ...place, ...row, balanced: scratches[index].balanced };
    else Object.assign(scratches[index], row);
  }
  // Images attached while earlier ones are still being read wait for them, in order.
  let attaching: Promise<void> = Promise.resolve();
  function attachImages(files: File[]) {
    if (!files.length || startingHere) return;
    attachmentError = '';
    if (!imagesSupported) {
      attachmentError = 'Images are unavailable for this agent.';
      return;
    }
    const generation = attachmentGeneration;
    attaching = attaching.then(() => readAttachments(files, generation));
    return attaching;
  }
  async function readAttachments(files: File[], generation: number) {
    if (generation !== attachmentGeneration) return;
    imagesLoading = true;
    try {
      const images = await Promise.all(files.map(readImage));
      if (generation !== attachmentGeneration) return;
      attachedImages = [...attachedImages, ...images];
    } catch (error) {
      if (generation === attachmentGeneration) attachmentError = (error as Error).message;
    } finally {
      if (generation === attachmentGeneration) {
        imagesLoading = false;
        followNotification();
      }
    }
  }
  function hasDraggedFiles(event: DragEvent) {
    return event.dataTransfer?.types.includes('Files') || !!event.dataTransfer?.files.length;
  }
  function dragImagesOver(event: DragEvent) {
    if (!hasDraggedFiles(event)) return;
    event.preventDefault();
    imageDragDepth = Math.max(1, imageDragDepth);
    if (event.dataTransfer) event.dataTransfer.dropEffect = imagesSupported ? 'copy' : 'none';
  }
  function dropImages(event: DragEvent) {
    const files = Array.from(event.dataTransfer?.files ?? []);
    if (!files.length) return;
    event.preventDefault();
    imageDragDepth = 0;
    composerInput?.focus();
    void attachImages(files);
  }
  // The computer that runs a chat's next reply, which sends the messages queued for it.
  function chatHost(conversation: Conversation) {
    const { settings, location } = conversation;
    const connection = workspace.fleet.connections.find((c) => c.id === settings.connectionId);
    const environment = connection?.environmentId ?? location?.environmentId;
    return environment ? executionHost(workspace.fleet, environment) : undefined;
  }
  /**
   * Whether this window sends a queued message once its chat's reply ends (src/lib/queue.ts): the
   * computer that runs the chat sends every device's, whether or not that device is awake, and a
   * device sends its own while that computer's app, or the relay, predates shared queues.
   */
  function sendsQueued(conversation: Conversation, item: QueuedMessage) {
    const host = chatHost(conversation);
    if (desktop() && host === installation?.id) return true;
    if (!installation || item.from !== installation.id) return false;
    if (!host) return desktop();
    const peer = presence.find((p) => p.environmentId === host);
    return !!peer && !peer.queues;
  }
  /** Whether the app that runs a chat knows what is about one of its sub-agents (`Message.about`). */
  function knowsSubAgents(conversation: Conversation) {
    const host = chatHost(conversation);
    if (!host || (desktop() && host === installation?.id)) return true;
    return !!presence.find((p) => p.environmentId === host)?.subAgents;
  }
  /**
   * Whether this computer's app sends what a chat waits to send (src-tauri/core/src/sends.rs), which
   * leaves this window only what goes to another computer.
   */
  function appSendsFor(conversation: Conversation) {
    const host = chatHost(conversation);
    return appSendsMessages() && (!host || host === installation?.id);
  }
  /** Whether this window itself sends a queued message once its chat's reply ends. */
  const windowSends = (conversation: Conversation, item: QueuedMessage) =>
    !appSendsFor(conversation) && sendsQueued(conversation, item);
  /** Whether the app is about to send a message this chat queued, which a new one goes behind. */
  const appSendsNext = (conversation: Conversation) =>
    appSendsFor(conversation) &&
    (queued[conversation.id] ?? []).some(
      (item) => !item.held && !takingBack[item.id] && sendsQueued(conversation, item),
    );
  // The messages this window sends once their chat's reply ends, by chat, for the shutdown watch.
  function queuedHere() {
    const here: Record<string, QueuedMessage[]> = {};
    for (const [id, items] of Object.entries(queued)) {
      const conversation = workspace.conversations.find((c) => c.id === id);
      const mine = conversation
        ? items.filter((item) => !item.held && sendsQueued(conversation, item))
        : [];
      if (mine.length) here[id] = mine;
    }
    return here;
  }
  /** Changes the shared list of queued messages and publishes it at once. */
  function changeQueue(change: (list: QueuedMessage[]) => QueuedMessage[]) {
    workspace.queuedMessages = change($state.snapshot(workspace.queuedMessages) ?? []);
    void persistSettings()
      .catch(() => {})
      .then(() => {
        if (paired) void syncNow(true);
      });
  }
  /** A deleted chat's queued messages go with it. */
  function dropQueue(id: string) {
    if (!queued[id]?.length) return;
    workspace.queuedMessages = withoutChat($state.snapshot(workspace.queuedMessages), id);
    marks.meta();
  }
  /**
   * Queues the composer's message behind the open chat's running reply, with the settings its writer
   * saw as they sent it. Its images go to the image stores first, the relay's too when another
   * computer runs the chat, and the draft stays as it was when they cannot.
   */
  async function queueMessage(
    id: string,
    message: Pick<QueuedMessage, 'text' | 'skills' | 'mentions' | 'chosenAt'> & {
      images: DraftImage[];
      settings: ChatSettings;
    },
  ) {
    const conversation = workspace.conversations.find((c) => c.id === id);
    if (!conversation || !installation) return;
    if (!message.text && !message.images.length) {
      attachmentError = 'Enter a message first.';
      return;
    }
    const session = workspaceSession;
    const from = installation.id;
    let images: StoredImage[] = [];
    if (message.images.length) {
      imagesSending = true;
      try {
        images = await storeChatImages(message.images);
        if (chatHost(conversation) !== from) await publishQueuedImages(images);
      } catch (error) {
        if (session === workspaceSession)
          attachmentError = `The images could not be kept: ${(error as Error)?.message ?? error}`;
        return;
      } finally {
        if (session === workspaceSession) imagesSending = false;
      }
      if (session !== workspaceSession || activeId !== id) return;
      // A draft edited while its images were kept is queued when it is sent again.
      if (prompt.trim() !== message.text || attachedImages !== message.images) return;
    }
    changeQueue(
      (list) =>
        enqueueMessage(list, {
          ...message,
          conversationId: id,
          images,
          mentionConnectionId: message.settings.connectionId,
          from,
        }).queue,
    );
    prompt = '';
    clearImages();
    if (!restAfterSending()) void tick().then(() => composerInput?.focus());
  }
  /**
   * Takes queued messages back into their chat's composer, ahead of its draft: the one whose X was
   * pressed, or those held after a stopped or failed reply on the device that queued them. Each
   * is held first, so no computer sends it meanwhile, and leaves the queue once its images are read
   * back from the image stores; one sent before its hold arrived stays sent.
   */
  async function takeBackQueued(id: string, items: QueuedMessage[]) {
    let taking = items
      .filter((item) => !takingBack[item.id])
      .map((item) => $state.snapshot(item) as QueuedMessage);
    if (!taking.length) return;
    for (const item of taking) takingBack[item.id] = true;
    const ids = taking.map((item) => item.id);
    const session = workspaceSession;
    if (taking.some((item) => !item.held)) {
      const conversation = workspace.conversations.find((c) => c.id === id);
      if (conversation && appSendsFor(conversation)) {
        // The app holds them, all but one it sent meanwhile, which stays sent. One written a moment
        // ago reaches it first.
        await flushPending().catch(() => {});
        const held = new Set(await holdQueuedHere(ids).catch((): string[] => []));
        if (session !== workspaceSession) return;
        for (const item of taking) if (!held.has(item.id)) delete takingBack[item.id];
        taking = taking.filter((item) => held.has(item.id));
        if (!taking.length) return;
        await adoptSynced([], [], true);
        if (session !== workspaceSession) return;
      } else changeQueue((list) => holdQueued(list, ids));
    }
    const composer = {
      connectionId: workspace.conversations.find((c) => c.id === id)?.settings.connectionId,
      mentionScope: activeId === id ? mentionSelection : draftOf(id).mentionScope,
    };
    const returned = await Promise.all(taking.map((item) => composerMessage(item, readChatImage)));
    if (session !== workspaceSession) return;
    for (const item of taking) delete takingBack[item.id];
    const still = new Set((workspace.queuedMessages ?? []).map((m) => m.id));
    const back = returned.filter(({ message }) => still.has(message.id));
    if (!back.length) return;
    changeQueue((list) => withoutQueued(list, back.map(({ message }) => message.id)));
    // Each goes ahead of what is there, so the oldest goes last and comes first.
    let draft = draftOf(id);
    for (const { message } of [...back].reverse())
      draft = returnedDraft(draft, message, composer).draft;
    setDraftOf(id, draft);
    if (activeId !== id) return;
    const unread = back.reduce((sum, { unread }) => sum + unread, 0);
    attachmentError = unread
      ? `${unread} image${unread === 1 ? '' : 's'} of the queued ${back.length === 1 ? 'message' : 'messages'} could not be read.`
      : '';
    void tick().then(() => composerInput?.focus());
  }
  // Messages queued behind a reply, from any device, go once it completes, sent by the computer
  // that runs the chat (`sendsQueued`); a reply that stopped or failed holds them instead, and so
  // do mentions chosen for another account, for the device that queued them to take back.
  $effect(() => {
    const steps: { conversation: Conversation; step: ReturnType<typeof queueStep> }[] = [];
    for (const [id, items] of Object.entries(queued)) {
      if (takingOver[id] || stopping[id]) continue;
      const conversation = workspace.conversations.find((c) => c.id === id);
      if (!conversation) continue;
      // This window sends with its own copy of the chat, and holds what was chosen for another account
      // than that has, whatever settings a message carries for the app.
      const mine = items
        .filter((item) => !takingBack[item.id] && windowSends(conversation, item))
        .map(({ settings: _, chosenAt: _at, ...item }): QueuedMessage => item);
      const step = queueStep(conversation, mine, conversationRunning(conversation));
      if (step.kind === 'hold' || (step.kind === 'send' && canSendQueued(conversation)))
        steps.push({ conversation, step });
    }
    if (steps.length)
      untrack(() => {
        for (const { conversation, step } of steps)
          if (step.kind === 'hold') changeQueue((list) => holdQueued(list, step.ids));
          else if (step.kind === 'send') sendQueued(conversation, step.message);
      });
  });
  // Messages this device queued that no longer go by themselves come back to the composer of their
  // chat while it is open here.
  $effect(() => {
    const id = activeId;
    const here = installation?.id;
    const held =
      id && here
        ? (queued[id] ?? []).filter((m) => m.held && m.from === here && !takingBack[m.id])
        : [];
    if (id && held.length) untrack(() => void takeBackQueued(id, held));
  });
  // A Claude reply that only waits for background work takes its chat's next queued message at
  // once, open or not, from the computer that sends it: it hands its process to the new reply and
  // ends. A refused message waits.
  $effect(() => {
    for (const [id, items] of Object.entries(queued)) {
      const conversation = workspace.conversations.find((c) => c.id === id);
      if (!conversation || takingOver[id] || stopping[id]) continue;
      const next = items.find((item) => !item.held && !takingBack[item.id]);
      if (
        !next ||
        !windowSends(conversation, next) ||
        !mentionsFit(next, conversation.settings.connectionId)
      )
        continue;
      const target = takeOverTarget(conversation, takeOverRefused, heardWaits);
      if (
        target &&
        steeringPending[target.reply.runId!] === undefined &&
        readyToSend(conversation)
      )
        untrack(() => takeOverQueued(conversation, target.reply, next));
    }
  });
  // The message and reply placeholder of a take-over this computer runs for another device,
  // added once as the host confirms it, exactly as that device adds them.
  function joinTakeOver(conversation: Conversation, request: RunRequest) {
    const added = request.takeOver?.messages.map((m) => messageSchema.safeParse(m));
    if (added?.length !== 2 || !added[0].success || !added[1].success) return;
    const [user, reply] = [added[0].data, added[1].data];
    if (
      user.role !== 'user' ||
      reply.role !== 'assistant' ||
      reply.id !== request.assistantId ||
      reply.runId !== request.runId ||
      conversation.messages.some((m) => m.id === user.id || m.id === reply.id)
    )
      return;
    conversation.messages.push(user, reply);
    conversation.updatedAt = reply.createdAt;
  }
  function takeOverQueued(conversation: Conversation, reply: Message, item: QueuedMessage) {
    const target = takeOverTarget(conversation, takeOverRefused, heardWaits);
    if (target?.reply !== reply) return;
    const next = $state.snapshot(item) as QueuedMessage;
    const id = conversation.id;
    takingOver[id] = next.id;
    const now = new Date().toISOString();
    const { provider, model } = conversation.settings;
    const catalog = modelCache.get(modelScopeKey(conversation.settings))?.catalog ?? fallbackModels;
    void startReply(conversation, {
      now,
      modelName: selectedModelName(model, modelChoices(catalog, provider, model)),
      takeOver: {
        reply,
        wait: target.wait,
        user: userMessage({ ...next, images: next.images ?? [] }, now),
        itemId: next.id,
      },
    });
  }
  // The composer's checks for a saved conversation, without the composer's own state.
  function canSendQueued(conversation: Conversation) {
    return (
      !conversationRunning(conversation) &&
      !stopping[conversation.id] &&
      readyToSend(conversation)
    );
  }
  // Whether the conversation's computer and account can take its next message.
  function readyToSend(conversation: Conversation) {
    const { settings, location } = conversation;
    const target = replyConnection(settings);
    return (
      loaded &&
      (!location ||
        !!settings.connectionId ||
        executionHost(workspace.fleet, location.environmentId) === installation?.id) &&
      (!location?.path ||
        locationConnections(workspace.fleet, location).some(
          (c) => c.id === settings.connectionId,
        )) &&
      (desktop() || paired) &&
      (desktop() || online) &&
      (!target.remote || (paired && !syncError)) &&
      !!target.status?.installed &&
      target.status.auth === 'ready'
    );
  }
  // Sends a queued message as its chat's next message, open or not, leaving the composer as it
  // is: its images are in the image stores since it was queued.
  function sendQueued(conversation: Conversation, item: QueuedMessage) {
    const next = $state.snapshot(item) as QueuedMessage;
    changeQueue((list) => withoutQueued(list, [next.id]));
    const now = new Date().toISOString();
    if (conversation.archived) conversation.archived = false;
    endRewind(conversation);
    addUserMessage(conversation, { ...next, images: next.images ?? [] }, now);
    const { provider, model } = conversation.settings;
    const catalog = modelCache.get(modelScopeKey(conversation.settings))?.catalog ?? fallbackModels;
    void startReply(conversation, {
      now,
      modelName: selectedModelName(model, modelChoices(catalog, provider, model)),
    });
  }
  /**
   * Sends the composer's message to the open chat's running reply. `chosen` is what the composer
   * found in it already, as `send` does; the Steer button looks for mentions itself.
   */
  async function steer(chosen?: Pick<QueuedMessage, 'skills' | 'mentions'>) {
    if (!steerReady || (!chosen && !canSteer) || !active || !observedReply?.runId) return;
    const reply = observedReply,
      runId = reply.runId!,
      draft = prompt,
      images = attachedImages,
      selected = activeId,
      session = workspaceSession,
      elsewhere = chatHost(active) !== installation?.id;
    const same = () =>
      session === workspaceSession &&
      activeId === selected &&
      prompt === draft &&
      attachedImages === images;
    attachmentError = draft.trim() || images.length ? '' : 'Enter a message first.';
    if (attachmentError) return;
    if (!chosen && steerCarries && hasComposerMentions) {
      if (preparingCommand) return;
      preparingCommand = true;
      try {
        chosen = await composerCommands?.submission();
      } finally {
        if (session === workspaceSession) preparingCommand = false;
      }
      if (!chosen || !same()) return;
    }
    // The images go to the image stores first, as a message's do.
    let stored: StoredImage[] = [];
    if (images.length) {
      imagesSending = true;
      try {
        stored = await storeChatImages(images);
        if (elsewhere) await publishQueuedImages(stored);
      } catch (error) {
        if (session === workspaceSession)
          attachmentError = `The images could not be kept: ${(error as Error)?.message ?? error}`;
        return;
      } finally {
        if (session === workspaceSession) imagesSending = false;
      }
      if (!same()) return;
    }
    // A skill is spelled as Codex names one, and an image alone goes by its name.
    const skill = chosen?.skills?.[0];
    const written = draft.trim();
    const text =
      (skill && written.startsWith(`/${skill.name}`) ? `$${written.slice(1)}` : written) ||
      images.map((image) => image.name).join(', ');
    const key = [text, ...stored.map((image) => image.id)].join('\n');
    if (steeringAttempt?.runId !== runId || steeringAttempt.key !== key)
      steeringAttempt = { runId, key, id: crypto.randomUUID() };
    const input = {
      id: steeringAttempt.id,
      text,
      ...(stored.length ? { images: stored } : {}),
      ...(chosen?.skills?.length ? { skills: $state.snapshot(chosen.skills) } : {}),
      ...(chosen?.mentions?.length ? { mentions: $state.snapshot(chosen.mentions) } : {}),
    };
    steeringPending[runId] = written;
    try {
      await steerRun(runId, input, reply.settings?.connectionId);
      if (session !== workspaceSession) return;
      if (same()) {
        prompt = '';
        clearImages();
        restAfterSending();
      }
      steeringAttempt = undefined;
      if (selected) saveSoon(selected);
    } catch (error) {
      if (session === workspaceSession && activeId === selected) attachmentError = String(error);
    } finally {
      delete steeringPending[runId];
    }
  }
  async function send(retry = false, compactRequest?: string) {
    if (activeSteering || readOnlyChat) return;
    // A new chat in Compare mode sends its task as the runs of a comparison.
    if (!retry && !compactRequest && compareDraft) return void sendComparison();
    if (preparingCommand) return;
    const session = workspaceSession;
    // Another account may be chosen as the message is prepared, which is not the one its mentions are of.
    const seen = { settings: $state.snapshot(selectedSettings), chosenAt: active?.chosenAt };
    let command: Awaited<ReturnType<ComposerCommands['submission']>>;
    if (!retry && !compactRequest) {
      const draft = prompt,
        selected = activeId;
      preparingCommand = true;
      try {
        command = await composerCommands?.submission();
      } finally {
        if (session === workspaceSession) preparingCommand = false;
      }
      if (session !== workspaceSession) return;
      if (!command || command.handled || prompt !== draft || activeId !== selected) return;
    }
    const compact = !!compactRequest || !!command?.compact || (retry && !!active?.messages.at(-1)?.compact);
    if (compact && (!canCompact || (!compactRequest && attachedImages.length))) {
      notice = 'Compaction needs an idle chat without attachments, and a reply since any account switch or rewind.';
      return;
    }
    const text = compactRequest ?? prompt.trim();
    const images = compactRequest ? [] : attachedImages;
    const skills = command?.skills;
    const mentions = command?.mentions;
    const asked = retry ? active?.messages.findLast((m) => m.role === 'user') : undefined;
    // One about a sub-agent goes where that is understood: an app from before would hand it to the chat's
    // own agent as if it were for that.
    if (asked?.about && active && !knowsSubAgents(active)) {
      notice = `Update Agent Studio on ${computerNameOf(chatHost(active))} to write to its sub-agents.`;
      return;
    }
    // A goal or review a Codex chat asked for goes again on Retry, as the command its message is.
    // One about a sub-agent is for that one, whatever it begins with.
    const again = active?.settings.provider === 'codex' ? asked : undefined;
    const retried = again?.about
      ? ''
      : (again?.blocks.find((b) => b.type === 'markdown')?.text ?? '');
    const goalOf = (value: ReturnType<typeof goalCommand>) =>
      value && !('error' in value) ? value : undefined;
    const goal = command?.goal ?? (retried ? goalOf(goalCommand(retried)) : undefined);
    const review = command?.review ?? (retried && !goal ? reviewCommand(retried) : undefined);
    if (!retry && activeId && activeRunning) {
      // A skill or mention chosen for another account waits for the reply that account gives.
      const elsewhere = accountSwitchPending && !!(skills?.length || mentions?.length);
      if (persistentReply && steerReady && !elsewhere) return void steer({ skills, mentions });
      // The reply is still running: the message waits for it in the chat's queue, which every
      // device shows and the computer running the chat sends from once the reply completes.
      if (!canQueue) return;
      return void queueMessage(activeId, { ...seen, text, images, skills, mentions });
    }
    // This computer's app sends what the chat queued before this as it ends a reply, so a message
    // written in that moment goes behind it.
    if (!retry && !compact && active && appSendsNext(active))
      return void queueMessage(active.id, { ...seen, text, images, skills, mentions });
    if (!canSend || (!retry && !text && !images.length)) return;
    // The images go to the image store before the message names them: this computer's on the
    // desktop, the relay's in a browser. A failure keeps them where they were.
    let stored: StoredImage[] = [];
    if (!retry && images.length) {
      const selected = activeId;
      imagesSending = true;
      try {
        stored = await storeChatImages(images);
      } catch (error) {
        if (session === workspaceSession)
          attachmentError = `The images could not be kept: ${(error as Error)?.message ?? error}`;
        return;
      } finally {
        if (session === workspaceSession) imagesSending = false;
      }
      if (session !== workspaceSession || activeId !== selected) return;
      // A draft edited while its images were kept goes out when it is sent again, which is
      // quick now that they are.
      if (prompt.trim() !== text || attachedImages !== images) return;
    }
    const isNewConversation = !active;
    const sentDraft = composerDraftKey;
    const scratch = scratchId;
    const flow = !active && !retry ? currentScratch?.workflow : undefined;
    // Where a new chat in a git repository starts is prepared first. One left meanwhile begins
    // out of sight.
    let start: ChatStart | undefined;
    if (startFolder) {
      start = await prepareStart(startFolder, text);
      if (!start) return;
    }
    const shown = !start || (!activeId && scratchId === scratch);
    // A chat at its end, including one that fits in its view, glides to the new message and
    // follows the reply; a reading position above the end stays where it is.
    // So does one that is in an answer it showed from its beginning, or what was sent would not show.
    const scroll = shown ? chatScroll : undefined;
    const reads =
      !!answerShown && !!scroll && !!chatColumn && showsAnswer(scroll, chatColumn, answerShown);
    if (scroll && !nearBottom) nearBottom = reads || atEnd(scroll);
    if (nearBottom) {
      holdPlace(undefined);
      passAnswers();
    }
    const glides = !!scroll && nearBottom && !reducedMotion();
    const now = new Date().toISOString();
    // A workflow chat's first message makes its workflow or mission first; a failure keeps it.
    let bound: Awaited<ReturnType<typeof bindWorkflowChat>> | undefined;
    if (flow) {
      try {
        bound = await bindWorkflowChat(flow, text);
      } catch (error) {
        if (session === workspaceSession) notice = String(error).replace(/^Error: /, '');
        return;
      }
      if (session !== workspaceSession || activeId) return;
      // A mission another computer runs starts its own chat there.
      if (!bound.conversationId) {
        prompt = '';
        clearImages();
        forgetDraft(sentDraft);
        dropScratch(sentDraft);
        openWorkflow(bound.runId!);
        return;
      }
    }
    let chatId = active?.id ?? '';
    if (isNewConversation) {
      const left = shown ? undefined : scratches.find((s) => s.id === scratch);
      const c: Conversation = {
        id: bound?.conversationId ?? start?.id ?? crypto.randomUUID(),
        settings: {
          ...structuredClone($state.snapshot(left?.settings ?? selectedSettings)),
          ...(bound ? { instructions: bound.instructions } : {}),
        },
        location: start?.location ?? (selectedLocation ? { ...selectedLocation } : undefined),
        ...(start?.worktree ? { worktree: start.worktree } : {}),
        title: text.slice(0, 80) || 'Image conversation',
        titleStatus: 'pending',
        createdAt: now,
        updatedAt: now,
        messages: [],
      };
      if (bound) workflows.own(c.id);
      workspace.conversations.unshift(c);
      chatId = c.id;
      if (shown) activeId = c.id;
    }
    const conversation = workspace.conversations.find((c) => c.id === chatId)!;
    if (glides) {
      // Armed before the message renders, so nothing jumps to it first.
      stopGlide();
      glide = {
        conversation: conversation.id,
        frame: 0,
        at: 0,
        start: 0,
        top: 0,
        range: 0,
        held: false,
        hastened: false,
      };
      void tick().then(() => startGlide(conversation.id));
    }
    if (conversation.archived) {
      conversation.archived = false;
      // A workflow's chat stays under Workflows.
      if (!hiddenChats.has(conversation.id)) revealConversation(conversation);
    }
    endRewind(conversation);
    if (retry && conversation.messages.at(-1)?.role === 'assistant') {
      const attempt = conversation.messages.at(-1)!;
      if (attempt.steering?.length || attempt.interim?.length || toldSubagents(attempt)) {
        // Preserve the attempt and its accepted inputs for portable history, or what it already
        // told the user, or was told for a sub-agent.
        const again = crypto.randomUUID();
        unsentMessages.add(again);
        conversation.messages.push({
          id: again,
          role: 'user',
          status: 'complete',
          createdAt: now,
          blocks: [
            {
              type: 'markdown',
              text: attempt.steering?.length
                ? 'Continue the previous request, including my steering. Check existing results before repeating any work.'
                : 'Continue the previous request. Check existing results before repeating any work.',
            },
          ],
          ...goesOnFor(conversation, attempt.id),
        });
      } else conversation.messages.pop();
    }
    if (!retry) {
      // Files named in the folder are the ones of the worktree the chat works in.
      const named =
        start?.worktree && mentions
          ? movedMentions(mentions, start.worktree.folder, start.location.path)
          : mentions;
      addUserMessage(conversation, { text, images: stored, skills, mentions: named }, now);
      if (!compactRequest) {
        if (shown) {
          prompt = '';
          clearImages();
          restAfterSending();
        }
        forgetDraft(sentDraft);
      }
    }
    // The scratch chat is now this conversation, whose composer continues as its draft.
    if (isNewConversation) {
      if (shown) composerDraftKey = draftKey.chat(conversation.id);
      dropScratch(sentDraft);
    }
    await startReply(conversation, {
      now,
      modelName: shown
        ? selectedModelName(conversation.settings.model, availableModels)
        : sentModelName(conversation.settings),
      queues: !retry && !compact,
      compact,
      ...(goal ? { goal } : {}),
      ...(review ? { review } : {}),
      created: isNewConversation,
      ...(bound?.mission ? { mission: bound.mission } : {}),
      ...(bound?.assistant ? { assistant: true } : {}),
    });
  }
  /**
   * What a workflow chat's first message makes: a new workflow whose
   * assistant the chat becomes, the assistant of an existing one, or a mission the chat
   * orchestrates. A mission another computer runs starts there, without this chat.
   */
  async function bindWorkflowChat(flow: ScratchWorkflow, text: string) {
    const conversationId = crypto.randomUUID();
    const actor = { kind: 'user' as const, ...(installation ? { environmentId: installation.id } : {}) };
    if (flow.mode === 'mission') {
      rememberWorkflowMode('mission');
      const settings = selectedSettings;
      const location = selectedLocation;
      const driver: RunDriverChoice = missionDriver ?? {
        preferred: workflowPickers.defaultDriver,
        elsewhere: true,
      };
      const here = driver.preferred === installation?.id;
      const runId = await workflows.startMission({
        title: '',
        text,
        ...(location?.path ? { location: { ...location } } : {}),
        orchestrator: {
          provider: settings.provider,
          connectionId: settings.connectionId ?? '',
          model: settings.model,
          reasoning: settings.reasoning,
        },
        driver,
        actor,
        ...(here && installation
          ? {
              chat: {
                conversationId,
                environmentId: installation.id,
                ...(settings.connectionId ? { connectionId: settings.connectionId } : {}),
              },
            }
          : {}),
      });
      workflowChatOpen[runId] = true;
      return {
        conversationId: here ? conversationId : undefined,
        runId,
        instructions: ORCHESTRATOR_INSTRUCTIONS,
        mission: { runId, role: 'orchestrator' as const },
        assistant: false,
      };
    }
    rememberWorkflowMode('workflow');
    let workflowId = flow.id;
    if (workflowId)
      await workflows.changeDefinition(workflowId, (d) => (d.assistant = { conversationId }));
    else {
      workflowId = crypto.randomUUID();
      const line = text.trim().split('\n')[0] ?? '';
      const name = line.length > 60 ? `${line.slice(0, 57).trimEnd()}…` : line || 'New workflow';
      const result = await workflows.saveDefinition(workflowId, null, {
        ...newDefinition(name, actor),
        assistant: { conversationId },
      });
      if (!result.ok) throw new Error('The workflow could not be saved.');
    }
    workflowChatOpen[workflowId] = true;
    return {
      conversationId,
      runId: undefined,
      instructions: assistantInstructions(workflowId),
      mission: undefined,
      assistant: true,
    };
  }
  function addUserMessage(
    conversation: Conversation,
    input: Pick<QueuedMessage, 'text' | 'skills' | 'mentions' | 'about'> & {
      // A queued message's, which it keeps as it is sent (src/lib/queue.ts).
      id?: string;
      images: StoredImage[];
      sentBy?: Message['sentBy'];
      senders?: Sender[];
      askedThrough?: string[];
    },
    now: string,
  ) {
    endLimitPlan(conversation, now);
    const message = userMessage(input, now);
    unsentMessages.add(message.id);
    conversation.messages.push(message);
  }
  // Messages written here whose reply has yet to be asked for, which the app adds to their chats.
  const unsentMessages = new Set<string>();
  // The chat goes on now, so the plan to go on after the limit that stopped it is used up, and
  // a rewind back to that reply leaves it waiting for the user.
  function endLimitPlan(conversation: Conversation, now: string) {
    const limited = limitedReply(conversation);
    if (limited?.autoContinue && !limited.autoContinue.off) {
      limited.autoContinue = { ...limited.autoContinue, off: true, changedAt: now };
      marks.chat(conversation.id, limited.id);
    }
  }
  /**
   * Adds to its chat the message another chat's agent sent it after its reply ended, or the line
   * naming what its background work reported, and follows the reply its parked CLI began by itself
   * for it (src/lib/peer-replies.ts). Like a sent message, it brings a chat in History back to
   * Active. A chat that already holds the reply, as after a reload of the window, follows it as any
   * reply the reload left running, and a reply whose chat is gone stops.
   */
  function takePeerReply(taken: PeerReply) {
    // A Stop was for the reply before it, whose end may come to this window after this.
    if (runs[taken.conversationId] !== taken.runId) delete stopping[taken.conversationId];
    const conversation = workspace.conversations.find((c) => c.id === taken.conversationId);
    if (!conversation || holdsRun(conversation, taken.runId)) {
      if (runs[taken.conversationId] !== taken.runId) followLiveReply(taken.runId);
      return;
    }
    const { message, reply } = peerReplyMessages(conversation, taken);
    if (conversation.archived) {
      conversation.archived = false;
      if (activeId === conversation.id) revealConversation(conversation);
    }
    endRewind(conversation);
    endLimitPlan(conversation, message.createdAt);
    conversation.messages.push(message, reply);
    conversation.updatedAt = message.createdAt;
    void persistChat(conversation.id);
    if (activeId === conversation.id) void scrollToEnd(true);
    void startReply(conversation, {
      now: reply.createdAt,
      modelName: reply.modelName ?? '',
      resume: conversation.messages.at(-1)!,
    });
  }
  // Replies this computer's app began by itself that this window has yet to follow, by run, with
  // their chats (src-tauri/core/src/sends.rs): the app saved each in its chat already, whose copy the
  // window takes as it takes what the app's sync saved, once no change of its own waits there.
  const begunReplies = new Map<string, string>();
  function takeBegunReply({ conversationId, runId }: BegunReply) {
    begunReplies.set(runId, conversationId);
    void adoptSynced([conversationId], [], true).then(followBegun);
  }
  function followBegun() {
    if (!loaded) return;
    for (const [runId, id] of begunReplies) {
      const conversation = workspace.conversations.find((c) => c.id === id);
      // One another device just started comes with the sync that brings it here.
      if (!conversation) continue;
      if (runs[id] === runId) begunReplies.delete(runId);
      const reply = holdsRun(conversation, runId)
        ? conversation.messages.findLast((m) => m.runId === runId)
        : undefined;
      if (!reply || !begunReplies.delete(runId) || reply.status !== 'running') continue;
      if (activeId === id) void scrollToEnd(true);
      void startReply(conversation, {
        now: reply.createdAt,
        modelName: reply.modelName ?? '',
        resume: reply,
      });
    }
  }
  // Whether what this start of the window changed is saved, from when on the app goes on with
  // chats by itself: it must not, say, send for a chat this start moves to History.
  let startSaved = $state(false);
  // The app hears which chats this window's workflows work in, since a workflow drives its own:
  // what it heard last, and the orchestrators of the runs this window drives.
  let toldWorkflows = '';
  function tellWorkflows() {
    if (!startSaved || !appSendsMessages()) return;
    const told = workflows.roles();
    const text = JSON.stringify(told);
    if (text === toldWorkflows) return;
    toldWorkflows = text;
    void tellWorkflowChats(told).catch(() => {
      toldWorkflows = '';
    });
  }
  $effect(() => {
    void startSaved;
    void workflows.chats;
    untrack(tellWorkflows);
  });
  /** Whether a chat holds the reply `runId`, read without making its messages reactive. */
  function holdsRun(conversation: Conversation, runId: string) {
    const messages = liveField(conversation, 'messages') as Message[];
    for (let index = (liveField(messages, 'length') as number) - 1; index >= 0; index--)
      if (liveField(liveField(messages, index) as Message, 'runId') === runId) return true;
    return false;
  }
  function userMessage(
    input: Pick<QueuedMessage, 'text' | 'skills' | 'mentions' | 'about'> & {
      // A queued message's, which it keeps as it is sent (src/lib/queue.ts).
      id?: string;
      images: StoredImage[];
      sentBy?: Message['sentBy'];
      senders?: Sender[];
      askedThrough?: string[];
    },
    now: string,
  ): Message {
    return {
      id: input.id ?? crypto.randomUUID(),
      role: 'user',
      ...(input.sentBy ? { sentBy: input.sentBy } : {}),
      ...(input.senders?.length ? { senders: input.senders } : {}),
      ...(input.askedThrough ? { askedThrough: input.askedThrough } : {}),
      ...(input.skills?.length ? { skills: input.skills } : {}),
      ...(input.mentions?.length ? { mentions: input.mentions } : {}),
      ...(input.about ? { about: input.about } : {}),
      blocks: [
        {
          type: 'markdown',
          text: input.text,
        },
      ],
      ...(input.images.length ? { images: input.images.map(storedImage) } : {}),
      status: 'complete',
      createdAt: now,
    };
  }
  /**
   * Replies a reload of the window left running, in the order of their chats' messages: two of one
   * chat (a reply waiting for background work and the message that took it over) are followed in
   * turn, so the later one is the chat's running reply, as it was.
   */
  function liveInChatOrder(live: LiveRun[]): LiveRun[] {
    const places = new Map<string, number>();
    for (const conversation of workspace.conversations)
      for (const message of conversation.messages)
        if (message.status === 'running' && message.runId) places.set(message.runId, places.size);
    return [...live].sort((a, b) => (places.get(a.runId) ?? -1) - (places.get(b.runId) ?? -1));
  }
  /**
   * Follows again a reply this computer ran on through a reload of the window (reply_feed.rs).
   * One no chat holds as running, whose chat went or recorded its end, is stopped and let go, but
   * for one another device `asked` for, whose chat may still be on its way here.
   */
  function followLiveReply(runId: string, conversationId?: string, asked = false) {
    for (const conversation of workspace.conversations) {
      const message = conversation.messages.find(
        (m) => m.role === 'assistant' && m.runId === runId,
      );
      if (!message) continue;
      if (message.status === 'running') {
        void startReply(conversation, {
          now: message.createdAt,
          modelName: message.modelName ?? '',
          resume: message,
        });
        return;
      }
      break;
    }
    // One the app began as this window read its chat joins the chat a moment later.
    if (appSendsMessages() && conversationId && (asked || heldChat(conversationId)))
      return takeBegunReply({ conversationId, runId });
    void cancelRun(runId)
      .catch(() => {})
      .then(() => followRun(runId, () => {}))
      .catch(() => {});
  }
  /**
   * Asks this computer's app to add a message and the reply that answers it to a chat and start the
   * reply (src-tauri/core/src/sends.rs). It goes in the queue of saves, after every change this
   * window made before it, such as the chat itself when it is new, and before any that follows,
   * which would be built on a chat without the two. Stop pressed meanwhile leaves it unsent.
   */
  async function askToSend(messageIds: string[], ask: SendAsk): Promise<SendAnswer | undefined> {
    const id = ask.conversationId;
    withholdMessages(id, messageIds);
    const saved = persistChat(id);
    const before = saveQueue;
    const asked = within(saved, replySaveWait).then(() =>
      stopping[id] ? undefined : sendMessage(ask),
    );
    saveQueue = Promise.allSettled([before, asked]).then(() => {});
    try {
      return await asked;
    } finally {
      withholdMessages(id);
    }
  }
  // Answer the conversation's latest messages and follow the reply until it ends. No reply changes
  // what new chats start with, which only a choice in a picker does (`changeSettings`).
  // A message that takes over a reply waiting for background work (`takeOver`) joins the
  // conversation only once the host confirms that reply handed over its process; until then it
  // stays queued, and a refusal leaves it there. A reply this computer ran on through a reload of
  // the window (`resume`) is followed again from its start (src-tauri/core/src/reply_feed.rs).
  async function startReply(
    conversation: Conversation,
    options: {
      now: string;
      modelName: string;
      compact?: boolean;
      created?: boolean;
      takeOver?: { reply: Message; wait: number; user: Message; itemId: string };
      // The mission a workflow's orchestrator chat drives, which gives it the mission tools.
      mission?: { runId: string; role: 'orchestrator' };
      // A static workflow's assistant whose workflow was saved just now, before the workflow
      // list names its chat.
      assistant?: boolean;
      resume?: Message;
      // A compaction this computer runs while the chat is idle, which leaves the chat where
      // its list had it (src/lib/idle-compact.ts).
      idle?: boolean;
      // A Codex goal set, resumed or cleared, or Codex's own review, in place of a turn.
      goal?: GoalAction;
      review?: ReviewRequest;
      // The message waits in the chat's queue when another reply of the chat began first.
      queues?: boolean;
      // Nothing of the message stays in the chat when another reply of it began first, and this
      // is called: one Agent Studio writes itself goes later.
      refused?: () => void;
    },
  ) {
    const { now, compact, takeOver, resume } = options;
    const mission = options.mission ?? workflows.missionOf(conversation.id);
    const assistant =
      options.assistant || workflows.workflowOf(conversation.id)?.kind === 'definition';
    const session = workspaceSession;
    // The computer that runs a reply publishes its progress; a reply routed to another computer
    // is published by that computer, so this copy of it is only saved here.
    const publishes = runsHere((resume?.settings ?? conversation.settings).connectionId);
    // This computer's app adds the reply it runs to the saved chat, with the message it answers,
    // and makes the run request from there (src-tauri/core/src/sends.rs).
    const asks = publishes && !resume && !takeOver && appSendsMessages();
    const last = conversation.messages.at(-1);
    const unsent = last?.role === 'user' && unsentMessages.delete(last.id) ? last : undefined;
    // The reply taken over ends as it hands over, with the text it has now.
    const history = resume || (asks && !options.created)
      ? []
      : historyFor(
          takeOver
            ? {
                ...conversation,
                messages: [
                  ...conversation.messages.map((m) =>
                    m.id === takeOver.reply.id ? { ...m, status: 'complete' as const } : m,
                  ),
                  takeOver.user,
                ],
              }
            : conversation,
        );
    // The reply this message follows, ahead of the placeholder of this one.
    const lastReply = lastReplyOf(conversation);
    // The sub-agent it is about, which its text leaves to the request to say.
    const written = takeOver?.user ?? conversation.messages.findLast((m) => m.role === 'user');
    const about = compact ? undefined : ($state.snapshot(written?.about) as Message['about']);
    const answers = $state.snapshot(
      answeredNext(
        takeOver
          ? { ...conversation, messages: [...conversation.messages, takeOver.user] }
          : conversation,
      ),
    ) as RunRequest['answers'];
    const rewound = rewoundSends.delete(conversation.id);
    const assistantId = resume?.id ?? crypto.randomUUID();
    const responseSettings = structuredClone(
      $state.snapshot(resume?.settings ?? conversation.settings),
    );
    const { chosenAt } = conversation;
    // An orchestrator's turns end, for its workflow to wake it with what happened, and so does what
    // another chat's agent asked for (`compose` in the core's sends/letter.rs).
    if (!resume && (mission || answersAgent(conversation.messages))) delete responseSettings.persistent;
    const runId = resume?.runId ?? crypto.randomUUID();
    // Legacy host bindings cannot tell an account switch from a moved chat by themselves.
    const accountSwitch =
      !asks &&
      !!responseSettings.connectionId &&
      conversation.messages.some(
        (m) =>
          m.role === 'assistant' &&
          !!m.settings?.connectionId &&
          m.settings.connectionId !== responseSettings.connectionId,
      );
    const placeholder: Message = resume ?? {
      id: assistantId,
      role: 'assistant',
      settings: responseSettings,
      modelName: options.modelName,
      executionLabel: responseSettings.connectionId
        ? connectionLabel(workspace.fleet, responseSettings.connectionId)
        : `${statusFor(responseSettings.provider)?.location ?? 'This computer'} · CLI login`,
      runId,
      ...(compact ? { compact: true } : {}),
      ...(options.idle ? { idleCompact: true } : {}),
      ...(takeOver ? { tookOver: takeOver.reply.id } : {}),
      ...(asks ? {} : { promptTokensEstimate: estimatePromptTokens(responseSettings, history) }),
      blocks: [],
      status: 'running',
      createdAt: now,
    };
    const added = takeOver
      ? [structuredClone($state.snapshot(takeOver.user)), structuredClone(placeholder)]
      : [];
    // This computer's app records a reply it runs in its chat itself, which this window then shows
    // and leaves out of its changes until the reply ends (src-tauri/core/src/reply_record.rs).
    const recorded = publishes && appRecordsReplies();
    let joined = !takeOver;
    const join = () => {
      joined = true;
      if (recorded) recordingReply(conversation.id, assistantId, true);
      if (takeOver) {
        changeQueue((list) => withoutQueued(list, [takeOver.itemId]));
        delete takingOver[conversation.id];
        if (conversation.archived) {
          conversation.archived = false;
          if (activeId === conversation.id) revealConversation(conversation);
        }
        endRewind(conversation);
        conversation.messages.push(takeOver.user);
      }
      if (!resume) {
        conversation.messages.push(placeholder);
        if (!options.idle) conversation.updatedAt = now;
      }
      runs[conversation.id] = runId;
      holdWork(conversation.id);
    };
    if (joined) join();
    const message = () => conversation.messages.find((m) => m.id === assistantId)!;
    const started = performance.now();
    // How long the reply has run: one followed again has run since it was sent.
    const elapsed = () =>
      resume ? Math.max(0, Date.now() - Date.parse(resume.createdAt)) : performance.now() - started;
    // Events of a take-over wait for the host to confirm it.
    const early: RunEvent[] = [];
    // Its computer runs on with it, or ended it, and this page no longer follows it: its chat says which.
    let left = false;
    try {
      const sent = asks
        ? await askToSend([...(unsent ? [unsent.id] : []), assistantId], {
            conversationId: conversation.id,
            ...(unsent ? { message: $state.snapshot(unsent) as Message } : {}),
            replyId: assistantId,
            runId,
            at: now,
            modelName: options.modelName,
            ...(compact ? { compact } : {}),
            ...(options.goal ? { goal: options.goal } : {}),
            ...(options.review ? { review: options.review } : {}),
            ...(mission ? { mission } : {}),
            ...(assistant ? { workflowAssistant: true } : {}),
            ...(rewound ? { rewound: true } : {}),
            settings: responseSettings,
          })
        : undefined;
      if (!asks && joined && !resume) await within(persistChat(conversation.id), replySaveWait);
      if (session !== workspaceSession) return;
      if (sent?.kind === 'busy') {
        if (!unsent || !(options.queues || options.refused) || !installation)
          throw new Error('This conversation is already responding. Stop it or wait for it to finish.');
        // The app began another reply of the chat first, such as one its CLI began by itself.
        joined = false;
        const ours = new Set([unsent.id, assistantId]);
        conversation.messages = conversation.messages.filter((m) => !ours.has(m.id));
        recordingReply(conversation.id, assistantId, false);
        if (runs[conversation.id] === runId) delete runs[conversation.id];
        // A Stop pressed meanwhile was for this reply, which never began.
        delete stopping[conversation.id];
        if (options.refused) return options.refused();
        const { images = [], skills, mentions } = $state.snapshot(unsent) as Message;
        const from = installation.id;
        changeQueue(
          (list) =>
            enqueueMessage(list, {
              conversationId: conversation.id,
              text: messageText(unsent),
              images: images as StoredImage[],
              skills,
              mentions,
              mentionConnectionId: responseSettings.connectionId,
              settings: responseSettings,
              chosenAt,
              from,
            }).queue,
        );
        return;
      }
      // What the app made of it: its size, its account's name and its model's.
      if (sent) {
        const { promptTokensEstimate, executionLabel, modelName, settings } = sent.reply;
        Object.assign(message(), { promptTokensEstimate, executionLabel, modelName, settings });
        if (stopping[conversation.id]) void cancelRun(runId).catch(() => {});
      }
      // The folder's icon is chosen after the title, so a new chat starts one background
      // request at a time beside its reply.
      const folder = projectLocation(conversation);
      if (options.created)
        void nameConversation(
          conversation.id,
          responseSettings.provider,
          history[0].text || 'A conversation about attached images',
          conversation.title,
          responseSettings.connectionId,
        ).then(() =>
          chooseFolderIcon(session, conversation.id, folder, responseSettings, history[0].text),
        );
      const instructions =
        responseSettings.provider === 'claude' ? claudeInstructions(workspace) : '';
      const codexText = responseSettings.provider === 'codex' ? codexInstructions(workspace) : '';
      const receive = (event: RunEvent) => {
        if (joined) return apply(event);
        if (event.kind !== 'takeover') return void early.push(event);
        join();
        void persistChat(conversation.id);
        if (activeId === conversation.id) void scrollToEnd(true);
        for (const event of early.splice(0)) apply(event);
      };
      const onEvent = (event: RunEvent) => {
        if (session === workspaceSession) receive(event);
      };
      const result = !sent && stopping[conversation.id]
        ? 'cancelled'
        : resume || sent
          ? await followRun(runId, onEvent)
          : await runAgent(
              {
                runId,
                ...(compact ? { compact: true } : {}),
                agent: responseSettings,
                ...(instructions.trim() ? { claudeInstructions: instructions } : {}),
                ...(codexText.trim() ? { codexInstructions: codexText } : {}),
                ...(options.goal ? { goal: options.goal } : {}),
                ...(options.review ? { review: options.review } : {}),
                ...(about ? { about } : {}),
                ...(answers ? { answers } : {}),
                // The relay alerts nobody over what another chat's agent hears.
                ...(answers?.answerTo ? { worksFor: answers.answerTo } : {}),
                messages: history,
                conversationId: conversation.id,
                historyRevision: conversation.historyRevision,
                assistantId,
                location: conversation.location?.path ? { ...conversation.location } : undefined,
                ...(conversation.worktree ? { worktree: { ...conversation.worktree } } : {}),
                ...(accountSwitch ? { accountSwitch: true } : {}),
                ...(conversation.forked ? { forked: true } : {}),
                ...(conversation.forkedFrom?.length
                  ? { forkedFrom: [...conversation.forkedFrom] }
                  : {}),
                ...(lastReply ? { lastReply } : {}),
                ...(rewound ? { rewound: true } : {}),
                ...(mission ? { mission } : {}),
                ...(assistant ? { workflowAssistant: true } : {}),
                ...(takeOver
                  ? {
                      takeOver: {
                        runId: takeOver.reply.runId!,
                        wait: takeOver.wait,
                        messages: added,
                      },
                    }
                  : {}),
              },
              onEvent,
            );
      if (session !== workspaceSession || !joined) return;
      message().status = result;
      if (result === 'complete') {
        openDelivered(conversation.id, message());
        const s = responseSettings.connectionId
          ? connectionStatuses[responseSettings.connectionId]
          : statusFor(responseSettings.provider);
        if (s) {
          s.auth = 'ready';
          s.detail = 'Connection verified by a completed response.';
        }
      }
    } catch (e) {
      if (session !== workspaceSession) return;
      if (!joined) {
        // The message stays queued for the reply's next idle stretch or its end.
        takeOverRefused[takeOver!.reply.runId!] = takeOver!.wait;
        delete takingOver[conversation.id];
        if (activeId === conversation.id && /new CLI process/.test(String(e)))
          notice = String(e).replace(/^Error: /, '');
        return;
      }
      if (e instanceof LostRequestError) {
        // One that computer took right before the relay went is in its chat by now.
        if (!e.taken) await syncNow(true);
        if (session !== workspaceSession) return;
        left = e.taken || message().status !== 'running' || message().blocks.length > 0;
        if (left) return;
      }
      message().status = 'error';
      message().error = e instanceof LostRequestError ? e.message : String(e);
      if (String(e).includes('login needs attention')) {
        const s = responseSettings.connectionId
          ? connectionStatuses[responseSettings.connectionId]
          : statusFor(responseSettings.provider);
        if (s) {
          s.auth = 'login';
          s.detail = 'Sign in through the CLI, then send another message.';
        }
      } else if (String(e).includes('Gemini connection could not be verified')) {
        const s = responseSettings.connectionId
          ? connectionStatuses[responseSettings.connectionId]
          : statusFor(responseSettings.provider);
        if (s) s.auth = 'unknown';
      }
    } finally {
      if (session === workspaceSession && left) {
        delete heardWaits[runId];
        delete questionDrafts[runId];
        if (runs[conversation.id] === runId) {
          delete runs[conversation.id];
          delete stopping[conversation.id];
        }
        void syncNow(true);
      } else if (session === workspaceSession && joined) {
        message().durationMs = message().accountUsage?.runDurationMs ?? elapsed();
        if (publishes) planContinue(conversation, message());
        delete message().backgroundWait;
        delete message().awaits;
        delete message().resting;
        delete heardWaits[runId];
        delete questionDrafts[runId];
        if (!options.idle && !message().idleCompact)
          conversation.updatedAt = new Date().toISOString();
        // The app saved the reply's end before it answered: what this window holds of it now,
        // such as a plan to go on after a usage limit, goes with the next change, merged there.
        if (recorded) recordingReply(conversation.id, assistantId, false);
        if (runs[conversation.id] === runId) {
          delete runs[conversation.id];
          delete stopping[conversation.id];
        }
        saveSoon(conversation.id);
        if (paired && !publishes && message().status === 'complete')
          monitored.completes(conversation.id);
        noteFinishedChats();
        // Publish the end of the reply at once rather than on the next poll: a window
        // behind others or minimized has its timers throttled to about once a minute,
        // which held back the phone alert for the chat by that long. A poll already under
        // way read the reply before it ended, so this one runs after it.
        if (paired) void syncNow(true);
        if (activeId === conversation.id) void scrollToEnd();
        void refreshUsage(responseSettings, true);
        // A workflow waiting for this reply goes on at once.
        workflows.nudge();
        // The next run of a comparison that runs one at a time starts as this one ends.
        advanceComparison(conversation.id);
        if (releaseAfterReply.has(conversation.id))
          setTimeout(() => releaseWorkflowChat(conversation.id));
      } else if (session === workspaceSession && takingOver[conversation.id] === takeOver?.itemId)
        delete takingOver[conversation.id];
    }
    function apply(event: RunEvent) {
      hearWait(runId, event);
      if (stopping[conversation.id]) void cancelRun(runId).catch(() => {});
      if (hearDraft(runId, event)) {
        if (activeId === conversation.id) void scrollToEnd(true);
        return;
      }
      const m = message();
      // Only a question tool can start asking, so other calls skip reading every block
      // of a reply that may hold thousands.
      const questionTool =
        event.kind === 'tool' && !!event.tool && !event.tool.parentId && asksTheUser(event.tool.name);
      const hadQuestion = questionTool && requestsAttention(m);
      const clock =
        applyReported(conversation, m, event, { here: publishes, sent: true }) === 'clock';
      if (event.kind === 'screen' && event.screen) screenSaved(event.screen.environmentId);
      localChanges++;
      // Every event goes out with the next sync, so other devices follow the text and
      // tool calls as they stream; saving to disk keeps its own, slower rate. Each changes this
      // one message, and a call's running time, which arrives every second, goes out without
      // hurry: a reply waiting on a long call no longer publishes its chat with every poll.
      if (!publishes) marks.received(conversation.id, m.id);
      else if (recorded) marks.recorded(conversation.id, m.id, clock);
      else if (clock) marks.quiet(conversation.id, m.id);
      else marks.chat(conversation.id, m.id);
      const asks =
        event.kind === 'question' ||
        event.kind === 'elicitation' ||
        (questionTool && !hadQuestion && requestsAttention(m));
      // The app saves what a reply it records reports, and sends a question on at once itself.
      if (savesAtOnce(event) || asks || (event.kind === 'reasoning' && streamSaveDue())) {
        if (!publishes) saveLocalSoon();
        else if (!recorded) saveSoon(conversation.id, m.id);
      }
      // A message of the agent's while its reply goes on marks the chat as unread, as an answer does.
      const told = event.kind === 'progress' && !!event.interim;
      if (told) noteFinishedChats();
      // A question waits for the reader, so it reaches the relay, and the phone alert,
      // at once rather than on a poll that a hidden window runs about once a minute. So does what
      // the agent tells them meanwhile.
      if ((asks || told) && publishes && !recorded && paired) void syncNow(true);
      if (activeId === conversation.id) void scrollToEnd(true);
    }
  }
  async function nameConversation(
    id: string,
    provider: ProviderId,
    firstMessage: string,
    fallback: string,
    connectionId?: string,
  ) {
    const session = workspaceSession;
    try {
      let result: Awaited<ReturnType<typeof generateTitle>> | undefined;
      for (let attempt = 1; ; attempt++) {
        try {
          result = await generateTitle(id, provider, firstMessage, connectionId);
          break;
        } catch (error) {
          // A computer names two new chats at a time; chats started together wait their turn.
          if (attempt >= 40 || !String(error).includes('Title generation is already busy'))
            throw error;
        }
        await new Promise((resolve) => setTimeout(resolve, 3000));
        if (
          session !== workspaceSession ||
          workspace.conversations.find((c) => c.id === id)?.titleStatus !== 'pending'
        )
          return;
      }
      if (session !== workspaceSession) return;
      const conversation = workspace.conversations.find((c) => c.id === id);
      if (
        !conversation ||
        conversation.titleStatus !== 'pending' ||
        conversation.title !== fallback
      )
        return;
      if (!result?.title?.trim()) throw new Error('No title returned');
      conversation.title = result.title;
      conversation.titleStatus = 'generated';
      conversation.titleSource = { provider: result.provider, model: result.model };
      saveSoon(conversation.id);
      void refreshUsage(conversation.settings, true);
    } catch {
      if (session !== workspaceSession) return;
      const conversation = workspace.conversations.find((c) => c.id === id);
      if (conversation?.titleStatus === 'pending') {
        conversation.titleStatus = 'fallback';
        saveSoon(conversation.id);
      }
    }
  }
  // Folders this window asked a model to choose an icon for, so a failed choice is tried again
  // only after the window reloads.
  const folderIconRequests = new Set<string>();
  // The first conversation in a folder without an icon has a small model of its agent choose
  // one from the catalog, as it names the conversation; every device then shows it. `session` is
  // the workspace the conversation started in, which the choice never outlives.
  async function chooseFolderIcon(
    session: number,
    id: string,
    location: ChatLocation | undefined,
    settings: ChatSettings,
    firstMessage: string,
  ) {
    if (session !== workspaceSession || !location?.path) return;
    const key = folderIconKey(location);
    if (folderIconRequests.has(key) || iconsByFolder.has(key)) return;
    folderIconRequests.add(key);
    try {
      let result: Awaited<ReturnType<typeof generateFolderIcon>> | undefined;
      for (let attempt = 1; ; attempt++) {
        try {
          result = await generateFolderIcon(
            id,
            settings.provider,
            location.path,
            firstMessage,
            settings.connectionId,
          );
          break;
        } catch (error) {
          // A computer chooses two icons at a time; folders started together wait their turn.
          if (attempt >= 40 || !String(error).includes('Folder icon choice is already busy'))
            throw error;
        }
        await new Promise((resolve) => setTimeout(resolve, 3000));
        if (session !== workspaceSession) return;
      }
      // Another device may have chosen one meanwhile.
      if (session !== workspaceSession || folderIconOf(iconsByFolder, location)) return;
      const icon = folderIconSchema.parse({
        environmentId: location.environmentId,
        path: location.path,
        icon: result.icon,
        source: { provider: result.provider, model: result.model },
        chosenAt: new Date().toISOString(),
      });
      workspace.folderIcons = withFolderIcon($state.snapshot(workspace.folderIcons), icon);
      await persistSettings();
    } catch {
      // The folder keeps the folder mark until a chat there after a reload tries again.
    }
  }
  /**
   * A reply this computer ran that a usage limit stopped: its chat goes on by itself once the
   * limit resets (src/lib/auto-continue.ts). A workflow's chats are left to the workflow, which
   * waits for resets itself, and a /compact reply to the next /compact.
   */
  function planContinue(conversation: Conversation, reply: Message) {
    if (
      // This computer's app plans for the replies it runs (src-tauri/core/src/sends/watch.rs).
      appSendsMessages() ||
      reply.autoContinue ||
      reply.compact ||
      limitedReply(conversation)?.id !== reply.id ||
      workflows.chats.has(conversation.id)
    )
      return;
    reply.autoContinue = startedPlan(Date.now());
    // Its time is often known at once, from the provider's line or the reading.
    setTimeout(continueLimitedChats);
  }
  /** Whether this computer runs a chat's next reply, and so makes it go on after a limit. */
  function drivesContinue(conversation: Conversation) {
    const { settings, location } = conversation;
    if (!desktop() || workflows.chats.has(conversation.id)) return false;
    if (settings.connectionId) return runsHere(settings.connectionId);
    return (
      !!location &&
      executionHost(workspace.fleet, location.executionEnvironmentId ?? location.environmentId) ===
        installation?.id
    );
  }
  // Chats on their way to going on after a usage limit, and when each last asked for a reading.
  const continuing = new Set<string>();
  const continueReads = new Map<string, number>();
  /** Takes the next step for each chat a usage limit stopped that this computer runs. */
  function continueLimitedChats() {
    // This computer's app goes on with its chats itself (src-tauri/core/src/sends/watch.rs).
    if (!loaded || !desktop() || !installation || appSendsMessages()) return;
    for (const conversation of workspace.conversations) {
      const plan = limitedReply(conversation)?.autoContinue;
      if (!plan || plan.off || continuing.has(conversation.id) || !drivesContinue(conversation))
        continue;
      const id = conversation.id;
      continuing.add(id);
      void continueChat(id)
        .catch(() => {})
        .finally(() => continuing.delete(id));
    }
  }
  async function continueChat(id: string) {
    const session = workspaceSession;
    const waiting = () => {
      const conversation = workspace.conversations.find((c) => c.id === id);
      const reply = conversation && limitedReply(conversation);
      return conversation && reply?.autoContinue && !reply.autoContinue.off
        ? { conversation, reply }
        : undefined;
    };
    let found = waiting();
    if (!found) return;
    // The usage of the account the chat's next message goes to.
    const { provider, connectionId } = found.conversation.settings;
    const account = { provider, model: '', connectionId };
    const reading = () => snapshotFor(usageSnapshots, account);
    let step = continueStep(found.conversation, reading(), Date.now());
    if (step.kind === 'read') {
      // A reading under way, or one asked for a moment ago, decides at the next look.
      if (usageLoading[usageKey(account)] || Date.now() - (continueReads.get(id) ?? 0) < 60_000)
        return;
      continueReads.set(id, Date.now());
      await refreshUsage(account, true);
      found = session === workspaceSession ? waiting() : undefined;
      if (!found || found.conversation.settings.connectionId !== connectionId) return;
      step = continueStep(found.conversation, reading(), Date.now(), true);
    }
    const { conversation, reply } = found;
    if (step.kind === 'plan') {
      reply.autoContinue = step.plan;
      saveSoon(conversation.id, reply.id);
    } else if (step.kind === 'send' && canSendQueued(conversation) && !takingOver[conversation.id])
      continueAfterLimit(conversation);
  }
  /**
   * Implements the plan a Codex chat's latest reply proposed, as Codex's own app does when its
   * user answers its "Implement this plan?" with "Yes": the message its app sends, in Build mode
   * from this message on (src/lib/plan-implementation.ts). The composer's draft stays as it is.
   */
  function implementPlan(conversation: Conversation) {
    const plan = conversation.messages.at(-1);
    if (!plan || !implementablePlan(conversation, plan) || !canSendQueued(conversation)) return;
    if (takingOver[conversation.id] || queued[conversation.id]?.length) return;
    const now = new Date().toISOString();
    if (conversation.archived) {
      conversation.archived = false;
      if (!hiddenChats.has(conversation.id)) revealConversation(conversation);
    }
    endRewind(conversation);
    settingsRevision++;
    choose(conversation, { ...conversation.settings, planMode: false });
    conversation.updatedAt = now;
    addUserMessage(conversation, { text: implementPlanText, images: [] }, now);
    void startReply(conversation, { now, modelName: sentModelName(conversation.settings) });
  }
  /**
   * Resumes or clears a Codex chat's goal from its bar above the composer, as /goal resume and
   * /goal clear do (src/lib/codex-goals.ts). The composer's draft stays as it is.
   */
  function actOnGoal(conversation: Conversation, action: 'resume' | 'clear') {
    if (conversation.settings.provider !== 'codex' || !canSendQueued(conversation)) return;
    if (takingOver[conversation.id] || queued[conversation.id]?.length) return;
    const now = new Date().toISOString();
    if (conversation.archived) {
      conversation.archived = false;
      if (!hiddenChats.has(conversation.id)) revealConversation(conversation);
    }
    endRewind(conversation);
    conversation.updatedAt = now;
    addUserMessage(conversation, { text: `/goal ${action}`, images: [] }, now);
    void startReply(conversation, {
      now,
      modelName: sentModelName(conversation.settings),
      goal: { action },
    });
  }
  /** Sends a chat a usage limit stopped its next message, once the limit reset. */
  function continueAfterLimit(conversation: Conversation) {
    const now = new Date().toISOString();
    if (conversation.archived) {
      conversation.archived = false;
      if (activeId === conversation.id) revealConversation(conversation);
    }
    endRewind(conversation);
    addUserMessage(conversation, { text: continueText, images: [], sentBy: 'limit' }, now);
    const { provider, model } = conversation.settings;
    const catalog = modelCache.get(modelScopeKey(conversation.settings))?.catalog ?? fallbackModels;
    void startReply(conversation, {
      now,
      modelName: selectedModelName(model, modelChoices(catalog, provider, model)),
    });
  }
  // The chats asked to go on after a stop, by the reply each ends in, until its computer's next sync
  // shows that it did, or for a while.
  let goingOn = $state<Record<string, string>>({});
  const goesOn = (c: Conversation) => !!goingOn[c.id] && goingOn[c.id] === c.messages.at(-1)?.id;
  /** Whether a chat waits for its user to go on after a stop cut it off (src/lib/started-chats.ts). */
  const waitsToGoOn = (c: Conversation) =>
    !!c.messages.at(-1)?.cutOff &&
    !goesOn(c) &&
    waitsAfterStop(c, (id) => conversationsById.get(id));
  /** Whether it asks what it had asked, and goes on with the answer. */
  const asksToGoOn = (c: Conversation) => waitsToGoOn(c) && stillAsks(c.messages.at(-1));
  /** Those that go on with one press, as the lists have them. */
  const cutOffChats = $derived(
    workspace.conversations.filter(
      (c) =>
        waitsToGoOn(c) &&
        !asksToGoOn(c) &&
        !workflowChats.has(c.id) &&
        !(snoozesByChat.has(c.id) && snoozeOf(c)),
    ),
  );
  /**
   * Has these chats go on from where a stop cut them off, or one with what its user answers to what it
   * had asked: the app of the computer that runs each sends it on.
   */
  async function goOnFrom(chats: readonly Conversation[], answer?: QuestionAnswer) {
    const session = workspaceSession;
    // One that asked for more goes on only once all of it is answered.
    const waits = (c: Conversation) =>
      !!answer && stillAsks(c.messages.at(-1), (asked) => asked.id !== answer.requestId);
    const asked = chats
      .filter((c) => !!answer || !goesOn(c))
      .map((c) => ({
        chat: c.id,
        reply: c.messages.at(-1)?.id ?? '',
        settings: c.settings,
        ...(answer ? { answer } : {}),
      }));
    const goes = new Set(chats.filter((c) => !waits(c)).map((c) => c.id));
    for (const { chat, reply } of asked) if (goes.has(chat)) goingOn[chat] = reply;
    const lets = (those: readonly { chat: string }[]) => {
      for (const { chat, reply } of asked)
        if (goingOn[chat] === reply && those.some((own) => own.chat === chat)) delete goingOn[chat];
    };
    let stayed: Stayed[];
    try {
      // After what was changed of them here, as a message goes.
      await within(saveQueue, replySaveWait);
      stayed = await goOnAfterStop(asked);
    } catch (error) {
      const why = String(error).replace(/^Error: /, '');
      stayed = asked.map(({ chat }) => ({ chat, error: why }));
    }
    if (session !== workspaceSession) return;
    setTimeout(() => lets(asked), 15_000);
    lets(stayed);
    if (stayed.length < asked.length) void pollRelayNow().catch(() => {});
    if (!stayed.length) return;
    if (answer) {
      const { chat, reply } = asked[0];
      // Where the chat went on without it, what it had asked is gone from here with the answer, so that
      // nothing else could say what became of that.
      await pollRelayNow().catch(() => {});
      const own = session === workspaceSession ? conversationsById.get(chat) : undefined;
      if (own && own.messages.at(-1)?.id !== reply) notice = `“${own.title}”: ${stayed[0].error}`;
      throw new Error(stayed[0].error);
    }
    const title = conversationsById.get(stayed[0].chat)?.title ?? 'A chat';
    const more = stayed.length > 1 ? ` And ${stayed.length - 1} more.` : '';
    notice = `“${title}” could not go on: ${stayed[0].error}${more}`;
  }
  /** What a reply shows of the stop that cut it off, and what has its chat go on from there. */
  function cutOffOf(conversation: Conversation, index: number) {
    const shown = cutOffShown(conversation.messages, index);
    if (!shown?.card || readOnlyChat) return shown;
    if (stillAsks(conversation.messages[index]))
      return {
        ...shown,
        answer: (answer: QuestionAnswer) => goOnFrom([conversation], answer),
      };
    const all = cutOffChats;
    // One an agent started goes on alone, or with the chat that started it.
    const among = all.length > 1 && !conversation.startedBy && waitsToGoOn(conversation);
    return {
      ...shown,
      going: goesOn(conversation),
      goOn: () => void goOnFrom([conversation]),
      ...(among ? { all: { count: all.length, goOn: () => void goOnFrom(all) } } : {}),
    };
  }
  /** Whether this computer compacts a chat while it is idle, where Settings turned that on. */
  function compactsWhenIdle(conversation: Conversation) {
    return (
      !!workspace.preferences.idleCompactTokens &&
      drivesContinue(conversation) &&
      !comparisonsByChat.has(conversation.id) &&
      // One that did its work for the chat that started it is seldom gone on with.
      !worksForStarter(conversation)
    );
  }
  // Idle chats compacting now, so each starts once.
  const idleCompacting = new Set<string>();
  /**
   * Compacts each idle Claude chat this computer runs whose prompt cache is about to expire, once
   * its context reached the size Settings names (src/lib/idle-compact.ts): one with nothing queued
   * whose account can answer, the way the chat's next message would go, and whose CLI is not at
   * work in a turn of its own.
   */
  function compactIdleChats() {
    const tokens = workspace.preferences.idleCompactTokens;
    // This computer's app compacts them itself (src-tauri/core/src/sends/watch.rs).
    if (!loaded || !desktop() || !installation || !tokens || appSendsMessages()) return;
    const now = Date.now();
    for (const conversation of workspace.conversations) {
      // Most chats wait in History, where nothing compacts.
      if (conversation.archived || conversation.settings.provider !== 'claude') continue;
      const id = conversation.id;
      const plan = idleCompactPlan(conversation, tokens, ownTurns[id]);
      if (!plan || !idleCompactDue(plan, now) || idleCompacting.has(id)) continue;
      if (!compactsWhenIdle(conversation) || queued[id]?.length || takingOver[id]) continue;
      if (!canSendQueued(conversation)) continue;
      const { provider, model, connectionId } = conversation.settings;
      const reading = snapshotFor(usageSnapshots, { provider, model: '', connectionId });
      if (exhaustedUntil(reading, { provider, model }, now) != null) continue;
      idleCompacting.add(id);
      const sent = new Date(now).toISOString();
      conversation.messages.push({
        ...userMessage({ text: '/compact', images: [] }, sent),
        idleCompact: true,
      });
      const catalog = modelCache.get(modelScopeKey(conversation.settings))?.catalog ?? fallbackModels;
      void startReply(conversation, {
        now: sent,
        modelName: selectedModelName(model, modelChoices(catalog, provider, model)),
        compact: true,
        idle: true,
      }).finally(() => idleCompacting.delete(id));
    }
  }
  /** Settings → Idle compaction: from which context this computer's idle Claude chats compact. */
  async function setIdleCompactTokens(tokens: number | undefined) {
    if (!loaded) throw new Error('The workspace is still loading.');
    const preferences = workspace.preferences;
    const before = preferences.idleCompactTokens;
    const set = (value: number | undefined) => {
      if (value) preferences.idleCompactTokens = value;
      else delete preferences.idleCompactTokens;
    };
    set(tokens);
    try {
      await persistLocal();
    } catch {
      set(before);
      throw new Error('The setting could not be saved.');
    }
  }
  /**
   * A chat the user moves to History or snoozes while it waits to go on after a usage limit waits
   * for them instead: once the limit resets, it waits atop the Active tab to be continued or
   * dismissed (requested 2026-12-05). The app's own move of every chat to History as it starts
   * leaves such a chat in Active instead.
   */
  function holdContinue(chat: Conversation) {
    const reply = limitedReply(chat);
    const plan = reply?.autoContinue;
    if (!reply || !plan || heldPlan(plan) === plan) return;
    reply.autoContinue = heldPlan(plan);
    saveSoon(chat.id, reply.id);
  }
  /** Keeps a chat from going on by itself after the usage limit that stopped its last reply. */
  function cancelContinue(conversationId: string, messageId: string) {
    const conversation = workspace.conversations.find((c) => c.id === conversationId);
    const reply = conversation && limitedReply(conversation);
    if (!reply || reply.id !== messageId || !reply.autoContinue || reply.autoContinue.off) return;
    reply.autoContinue = { ...reply.autoContinue, off: true, changedAt: new Date().toISOString() };
    saveSoon(conversationId, messageId);
    // The computer running the chat may be about to send it.
    if (paired) void syncNow(true);
  }
  /**
   * Ends the replies saved as running that this computer runs without holding their run, here and
   * on every device: nothing else would end one. Stop never changed one, steering found it ended and
   * a queued message waited for it for good (2026-10-15). `now` names a chat whose replies end at
   * the first check, as Stop asks.
   */
  async function endAbandonedReplies(now?: string) {
    if (!loaded || !paired) return;
    const session = workspaceSession;
    let ended: Awaited<ReturnType<typeof abandonedReplies>>;
    try {
      ended = await abandonedReplies(workspace.conversations, now);
    } catch {
      // The next check looks again.
      return;
    }
    if (session !== workspaceSession || !ended.length) return;
    for (const { conversationId, messageId } of ended) {
      const conversation = workspace.conversations.find((c) => c.id === conversationId);
      const message = conversation?.messages.find((m) => m.id === messageId);
      if (!conversation || message?.status !== 'running') continue;
      message.status = 'cancelled';
      message.error = abandonedReplyError;
      delete message.backgroundWait;
      delete message.awaits;
      delete message.resting;
      delete heardWaits[message.runId!];
      delete questionDrafts[message.runId!];
      saveSoon(conversation.id, message.id);
    }
    noteFinishedChats();
    void syncNow(true);
  }
  async function stop() {
    const conversationId = activeId;
    const ownedRun = conversationId ? runs[conversationId] : undefined;
    const id = ownedRun ?? observedReply?.runId;
    if (!conversationId || !id || stopping[conversationId]) return;
    if (!ownedRun) {
      try {
        await cancelRun(id, observedReply?.settings?.connectionId);
        await endAbandonedReplies(conversationId);
      } catch (e) {
        notice = String(e);
      }
      return;
    }
    stopping[conversationId] = true;
    try {
      await cancelRun(id, observedReply?.settings?.connectionId);
    } catch (e) {
      notice = String(e);
      if (runs[conversationId] === ownedRun) delete stopping[conversationId];
    }
  }
  async function login(id: ProviderId, connectionId?: string) {
    try {
      // One opened on another computer goes on reporting to this window until it ends.
      const view = await signIn(id, connectionId, applySignIn);
      if (view) {
        notice = view.userCode
          ? `Open the sign-in page and enter ${view.userCode} to sign in to ${providers[id].name}.`
          : `Finish signing in to ${providers[id].name} in your browser.`;
        signInPrompt = { key: signInKey(view), text: notice };
        applySignIn(view);
        return;
      }
      // Antigravity signs in in a terminal of its own, so its account is followed instead.
      pendingSignIns.set(connectionId ?? id, {
        provider: id,
        connectionId,
        until: Date.now() + 10 * 60_000,
      });
      notice = `Finish signing in through ${providers[id].name}.`;
      signInPrompt = { key: connectionId ?? id, text: notice };
      void refresh();
    } catch (e) {
      notice = String(e);
      throw e;
    }
  }
  // The CLI reports how its sign-in ended. Once it saved a login, the account is checked at
  // once and reads connected; a sign-in that failed or expired says why on its account.
  function applySignIn(view: SignInView) {
    const key = signInKey(view);
    const update = signInUpdate(signIns[key], view);
    if (update === 'ignore') return;
    if (update === 'show' || update === 'ended') signIns[key] = view;
    else delete signIns[key];
    if (update !== 'show') endSignInPrompt(key);
    if (update === 'connected') {
      pendingSignIns.set(key, {
        provider: view.provider,
        connectionId: view.connectionId,
        until: Date.now() + 60_000,
      });
      void checkSignIn();
    } else if (update === 'ended') {
      const connection = workspace.fleet.connections.find((c) => c.id === view.connectionId);
      const account = workspace.fleet.accounts.find((a) => a.id === connection?.accountId);
      notice = `${providers[view.provider].name}${account ? ` · ${account.name}` : ''}: ${view.message}`;
    }
  }
  async function stopSignIn(view: SignInView) {
    const key = signInKey(view);
    if (signIns[key]?.id === view.id) {
      delete signIns[key];
      endSignInPrompt(key);
    }
    await cancelSignIn(view.id);
  }
  async function sendSignInCode(view: SignInView, code: string) {
    applySignIn(await submitSignInCode(view.id, code));
  }
  // An export stands on its own: its images carry their bytes, which the desktop reads from its
  // image store and a browser from the relay's. Images neither holds keep their references.
  const unexported = (missing: number, lost: string[] = []) =>
    (missing
      ? ` ${missing} ${missing === 1 ? 'image was' : 'images were'} not available and ${missing === 1 ? 'keeps its reference' : 'keep their references'}.`
      : '') +
    (lost.length
      ? ` The relay has lost a part of ${lost.map((title) => `“${title}”`).join(', ')}, which this file lacks as well. A computer that has all of ${lost.length === 1 ? 'the chat' : 'these chats'} can export ${lost.length === 1 ? 'it' : 'them'} whole.`
      : '');
  async function exportWorkspace() {
    try {
      // Workflows go with the export, from their own store.
      const workflowStore = await workflows.exportAll().catch(() => undefined);
      if (desktop()) {
        // Queued messages wait for replies on this workspace's computers, so they stay out. The
        // app writes each chat as its file holds it, with the work the window leaves there.
        const exported = await exportSaved({
          ...detached(workspace),
          queuedMessages: undefined,
          ...(workflowStore ? { workflowStore } : {}),
        });
        notice = `Workspace exported to ${exported.path}.${unexported(exported.missingImages)}`;
      } else {
        // A light Viewer puts back each chat's work from the relay as it writes the file.
        const { blob, missing, lost } = await browserExport({
          ...detached(workspace),
          queuedMessages: undefined,
          ...(workflowStore ? { workflowStore } : {}),
        } as Workspace);
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = 'agent-studio-workspace.json';
        a.click();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
        if (missing || lost.length) notice = `Workspace exported.${unexported(missing, lost)}`;
      }
    } catch (e) {
      notice = String(e);
    }
  }
  function keyboard(event: KeyboardEvent) {
    if (event.key === 'Tab' && (editorOpen || contextOpen || deletion)) {
      const modal = document.querySelector(
        deletion ? '[role="alertdialog"]' : '[aria-modal="true"]',
      );
      const elements = modal?.querySelectorAll<HTMLElement>(
        'button:not([disabled]), input, textarea, select, summary, [tabindex="0"]',
      );
      if (elements?.length) {
        const first = elements[0],
          last = elements[elements.length - 1];
        if (
          !modal?.contains(document.activeElement) ||
          (event.shiftKey && document.activeElement === first)
        ) {
          event.preventDefault();
          (event.shiftKey ? last : first).focus();
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault();
          first.focus();
        }
      }
    }
    if (event.key === 'Escape') {
      editorOpen = false;
      contextOpen = false;
      timeReportOpen = null;
      if (!deleting) deletion = null;
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'n') {
      event.preventDefault();
      if (!deletion) newChat();
    }
  }
</script>

<svelte:head
  ><title>{desktop() ? 'Agent Studio' : 'Agent Studio Viewer'}</title><meta
    name="description"
    content="Your AI agents, together in one local workspace."
  /></svelte:head
>
<svelte:window
  bind:innerWidth={viewportWidth}
  onpointerdowncapture={releaseHiddenDialogs}
  onclick={restComposer}
  onkeydown={(event) => {
    if (!desktop() && !paired) return;
    // Native modal dialogs own their keyboard navigation, including inside the drawer.
    if (event.target instanceof Element && event.target.closest('dialog[open]')) return;
    if (mobile && sidebarOpen && !deletion) {
      if (event.key === 'Escape') {
        event.preventDefault();
        void toggleSidebar(false);
        return;
      }
      if (event.key === 'Tab') {
        const elements = [
          ...(sidebarElement?.querySelectorAll<HTMLElement>(
            'button:not(:disabled), input, [tabindex="0"]',
          ) ?? []),
        ].filter((element) => element.getClientRects().length);
        const first = elements[0],
          last = elements.at(-1);
        if (event.shiftKey && document.activeElement === first) {
          event.preventDefault();
          last?.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault();
          first?.focus();
        }
      }
    }
    if (event.key === 'Escape') {
      imageDragDepth = 0;
      workflowMenu = false;
    }
    keyboard(event);
  }}
  ondragover={(event) => {
    if (hasDraggedFiles(event)) event.preventDefault();
  }}
  ondrop={(event) => {
    if (hasDraggedFiles(event)) event.preventDefault();
    imageDragDepth = 0;
  }}
  ondragend={() => (imageDragDepth = 0)}
  onblur={() => (imageDragDepth = 0)}
  onclickcapture={codeBlockClick}
  onpointerdown={(event) => {
    // The Make a workflow menu closes on a press outside it.
    if (workflowMenu && !(event.target instanceof Element && event.target.closest('.workflow-from-chat')))
      workflowMenu = false;
  }}
/>

<!-- A chat's row in the sidebar. A pinned chat's row, atop its tab, shows its folder's icon. -->
{#snippet conversationRow(c: Conversation, pinned?: PinnedChat)}{@const runningReply =
    c.messages.find((m) => m.status === 'running')}{@const limited =
    !runningReply && atLimit(c, limitNow)}{@const finished =
    !runningReply &&
    !limited &&
    !monitoredList.has(c.id) &&
    !!finishedChats[c.id] &&
    !worksForStarter(c, toldReply(c.messages)?.id)}{@const told =
    !!runningReply && !!finishedChats[c.id]}{@const cut =
    !runningReply && waitsToGoOn(c)}{@const monitors =
    runningReply ? undefined : rowMonitors(c)}{@const plan =
    runningReply && runningPlanProgress(c.messages)}{@const snoozed =
    snoozesByChat.has(c.id) && !!snoozeOf(c)}{@const compared = comparisonsByChat.get(
    c.id,
  )}{@const standing = pcMarks(
    pcNow,
    compared ? compared.runs.map((run) => run.conversationId) : [c.id],
    pcChatTitle,
  )}{@const compacting = compactingNow(runningReply)}{@const rest =
    runningReply && restsNow(runningReply)}{@const mail = pcUnread.get(c.id)}{@const mailNote =
    mail && unreadNote(mail, pcChatTitle)}{@const notes = [
    ...rowNotes(finished, monitors, plan, snoozed),
    ...(limited ? limitNotes(c, Date.now()) : []),
    ...(compacting ? ['Compacting context'] : []),
    ...(told ? ['New message'] : []),
    ...(rest ? [restingLabel(rest, clock.now)] : []),
    ...((runningReply ? awaitingAnswer(runningReply) : asksToGoOn(c)) ? ['Waiting for you'] : []),
    ...(cut ? ['Cut off'] : []),
    ...(mailNote ? [mailNote] : []),
    ...standing.map((mark) => mark.title),
  ]}{@const asking =
    runningReply ? awaitingAnswer(runningReply) : asksToGoOn(c)}{@const uses = rowUses(c, runningReply)}{@const current = chatShown(c)}{@const subchats =
    subchatsShown === 'off'
      ? noSubchats
      : (subchatPlaces.byChat.get(c.id) ?? noSubchats)}{@const agents =
    runningReply && subchatsShown === 'all'
      ? workingSubagents(c.messages)
      : noAgents}{@const started = startedUnder(c.id)}{@const shownBelow =
    startedShown(started)}{@const nested =
    subchats.length > 0 || agents.length > 0 || shownBelow.length > 0}{@const folded =
    nested && !!foldedSubchats[`chat:${c.id}`]}{@const asksBelow =
    folded ? started.filter(asksNow) : []}<!-- What asks is out of sight there, and the row looks as that
    does, with nothing of its own beside it. -->{@const forBelow =
    !asking && asksBelow.length > 0}{@const icon = rowIcon({
    marks: standing,
    asking: asking || forBelow,
    compacting,
    snoozed: !runningReply && snoozed,
    limited,
    monitored: !!(monitors?.running || monitors?.acting),
    resting: !!rest,
  })}{@const steps = forBelow ? undefined : plan}{@const archivable =
    !c.archived && !conversationRunning(c) && !started.some(conversationRunning)}{@const stand =
    c.archived
      ? undefined
      : rowStands({
          // The app's own compaction of an idle chat is no work of its agent's.
          works:
            (!!runningReply && !runningReply.idleCompact) ||
            goesOn(c) ||
            monitoredList.has(c.id) ||
            standing.length > 0,
          waits:
            limited ||
            !!rest ||
            (!runningReply && monitoredList.has(c.id) && !monitors?.acting) ||
            standing.some((mark) => mark.kind === 'waiting' || mark.kind === 'turn'),
          asks: asking || forBelow,
          cut,
          ended: finished,
          failed: finished && failedReply(toldReply(c.messages)),
          listed: true,
        })}{@const since = stand && !forBelow ? standsSince(c) : undefined}{@const look = rowLook(
    stand,
    since,
  )}
  <!-- What works for the chat lies under its row (src/lib/subchats.ts), moving with it. -->
  <div class="conversation-entry" data-order={c.id}>
  <div
    class={['conversation-row', look.classes, steps && 'planned']}
    class:nested
    class:folded
    class:archivable
    class:on={current}
    style:--at={steps ? `${(100 * steps.count) / steps.total}%` : undefined}
  >
    {#if look.marked}<RowLights />{/if}<button
      class="conversation-item"
      class:pinned-item={!!pinned}
      class:current={current}
      aria-current={current ? 'page' : undefined}
      aria-describedby={`uses-${c.id} stands-${c.id}`}
      aria-haspopup="menu"
      data-conversation={c.id}
      data-order-handle
      aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
      oncontextmenu={(event) => openConversationMenu(event, c.id)}
      onkeydown={(event) => {
        if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10'))
          openConversationMenu(event, c.id);
        else keyToMove(event);
      }}
      onpointerdown={(event) => {
        startTouchMenu(event, c.id);
        pressToMove(event);
      }}
      onpointermove={moveTouchMenu}
      onpointerup={cancelTouchMenu}
      onpointercancel={cancelTouchMenu}
      onclick={(event) => {
        if (longPressedConversation === c.id) {
          event.preventDefault();
          longPressedConversation = undefined;
        } else openConversation(c);
      }}
      title={[
        c.title,
        ...(compared ? [`${compared.runs.length} runs`] : []),
        ...notes,
        ...asksBelow.map((sub) => `${sub.title} waits for you`),
      ].join(' · ')}
      aria-label={notes.length || compared || asksBelow.length
        ? [
            c.title,
            ...(compared ? [`comparison of ${compared.runs.length} runs`] : []),
            ...notes.map((note) => note.toLowerCase()),
            ...asksBelow.map((sub) => `${sub.title} waits for you`),
          ].join(', ')
        : undefined}
      ><ChatUses
        id={`uses-${c.id}`}
        mark={uses.mark}
        color={uses.color}
        label={uses.label}
      />{#if compared}<Columns3
          size={13}
          class="conversation-compare"
          aria-hidden="true"
        />{:else if pinned?.location?.path}<FolderIcon
          icon={folderIconOf(iconsByFolder, pinned.location)?.icon}
          size={13}
        />{:else if pinned}<MessageCircle size={13} aria-hidden="true" />{/if}{#if stand && look.marked && appearance.settings.rows.mark.includes('badge')}<RowMark
          {stand}
          on
        />{/if}<RowTitle title={c.title} {stand} marked={look.marked} /><!-- A message another chat sent it waits in an envelope, where its flight lands, until its
           agent reads it; the envelope's block is its chat's, so a row reused for another chat
           never plays its going. Nor does one that gives way to what asks below: it is still to be
           read. -->{#if !forBelow}{#key c.id}{#if mail}<i
            class="conversation-mail"
            class:arriving={mailArriving.has(c.id)}
            aria-hidden="true"
            out:mailRead><Mail size={14} /></i
          >{/if}{/key}{/if}<!-- One icon at most for what the chat does or waits for (`rowIcon`, requested
           2026-12-16), which the row's hover says in full. It comes before the plan's count, which
           stays beside the reply's time (requested 2026-12-07).
      -->{#if icon?.kind === 'compacting'}<CompactingMark
          class={runningReply?.idleCompact
            ? 'conversation-compacting idle'
            : 'conversation-compacting'}
        />{:else if icon?.kind === 'snoozed'}<AlarmClock
          size={14}
          class="conversation-snoozed"
          aria-hidden="true"
        />{:else if icon?.kind === 'limited'}<LimitMark
          wait={limitWait(c.messages[c.messages.length - 1], c.settings.provider)}
          class="conversation-limited"
        />{:else if icon?.kind === 'monitor'}<MonitorMark
          class="conversation-monitoring"
        />{:else if icon?.kind === 'reserving'}<GaugeMark
          class="conversation-reserving"
          reading={icon.measuring ? 'measuring' : 'waiting'}
        />{:else if icon?.kind === 'waiting'}<HourglassMark
          class="conversation-held"
        />{:else if icon?.kind === 'turn'}<Flag
          size={14}
          class="conversation-turn"
          aria-hidden="true"
        />{:else if icon && icon.kind !== 'resting'}<WorkMark
          kind={icon.kind}
          class="conversation-working"
        />{/if}{#if steps}<small class="conversation-plan" aria-hidden="true"
          >{steps.count}/{steps.total}</small
        >{/if}{#if asking || forBelow}{#if !stand}<i
            class="conversation-waiting"
            aria-hidden="true"><MessageCircleQuestionMark size={14} aria-hidden="true" /></i
          >{/if}{:else if goesOn(c)}<Spinner
          size={14}
          class="conversation-running"
        />{:else if icon?.kind === 'resting'}<Moon
          size={14}
          class="conversation-resting"
          aria-hidden="true"
        />{:else if runningReply}{@const started = Date.parse(
          runningReply.createdAt,
        )}{#if Number.isFinite(started)}<span
            class="conversation-running"
            class:idle={!!runningReply.idleCompact}
            aria-hidden="true">{toolElapsed(Math.max(0, clock.now - started))}</span
          >{:else}<Spinner size={14} class="conversation-running" />{/if}{/if}{#if (told && !forBelow) || (finished && !stand)}<i
          class="conversation-finished conversation-told"
          aria-hidden="true"
        ></i>{/if}{#if stand && (forBelow || !runningReply?.idleCompact)}<RowEnd
          id={`stands-${c.id}`}
          {stand}
          {since}
        />{/if}</button
    >{#if archivable}<button
        class="conversation-archive"
        title="Move to history"
        aria-label={`Move ${c.title} to history`}
        onclick={(event) => archiveRow(event, c)}><Archive size={14} aria-hidden="true" /></button
      >{/if}{#if nested}{@render subchatToggle(`chat:${c.id}`, c.title, folded)}{/if}
  </div>
  {#if nested && !folded}{@render subchatRows(subchats, c.title, agents, c, shownBelow)}{/if}
  </div>
{/snippet}

<!-- A row with rows under it folds them away with a chevron at its end, as a folder does
     (requested 2026-12-20). -->
{#snippet subchatToggle(key: string, owner: string, folded: boolean)}<button
    class="subchat-toggle"
    title="Sub-chats"
    aria-label={`${owner}: sub-chats`}
    aria-expanded={!folded}
    onclick={() => foldSubchats(key, !folded)}
    ><ChevronRight size={12} class={folded ? '' : 'expanded-chevron'} aria-hidden="true" /></button
  >{/snippet}

<!-- The rows under a chat or workflow (requested 2026-12-20), of what works now: the sub-agents its
     running reply runs, the chats its agent started (src/lib/started-chats.ts) and the chats of the
     runs in progress it started or holds, each opening where it is shown (src/lib/subchats.ts). A
     run none of whose chats works stands in their place. -->
{#snippet subchatRows(
  items: readonly Subchat[],
  owner: string,
  agents: readonly WorkingSubagent[] = noAgents,
  chat?: Conversation,
  started: readonly Conversation[] = noStarted,
)}<ul
    class="subchats"
    aria-label={`${owner}: sub-chats`}
  >
    {#each agents as agent (`${agent.messageId}:${agent.id}`)}{@const shown =
        !!chat &&
        chatShown(chat) &&
        subagentView?.messageId === agent.messageId &&
        subagentView.agentId === agent.id}{@const account = chat
        ? rowAccounts.get(chat.settings.connectionId ?? '')
        : undefined}<li class="stands is-work under" class:on={shown}>
        <button
          class="subchat-item"
          class:current={shown}
          aria-current={shown ? 'true' : undefined}
          title={[agent.name, agent.model].filter(Boolean).join(' · ')}
          onclick={() => chat && openChatSubagent(chat, agent)}
          >{#if agent.model}<ChatUses
              id={`subagent-uses-${agent.messageId}-${agent.id}`}
              mark={modelMark(agent.provider, agent.model)}
              color={account?.color}
              label={[agent.model, account?.name].filter(Boolean).join(' · ')}
            />{:else}<Bot size={13} class="subchat-icon" aria-hidden="true" />{/if}<RowTitle
            title={agent.name}
            stand="works"
          />{#if agent.startedAt !== undefined}<span class="conversation-running" aria-hidden="true"
              >{toolElapsed(Math.max(0, clock.now - agent.startedAt))}</span
            >{:else}<Spinner size={14} class="conversation-running" />{/if}</button
        >
      </li>{/each}
    {#each started as sub (sub.id)}{@const reply = sub.messages.find(
        (m) => m.status === 'running',
      )}{@const asking = reply ? awaitingAnswer(reply) : asksToGoOn(sub)}{@const cut =
        !reply && !asking && waitsToGoOn(sub)}{@const limited =
        !reply && atLimit(sub, limitNow)}{@const finished = unreadUnder(sub)}{@const uses = rowUses(
        sub,
        reply,
      )}{@const shown = chatShown(sub)}{@const began = reply
        ? Date.parse(reply.createdAt)
        : NaN}{@const notes = [
        ...(asking ? ['Waiting for you'] : []),
        ...(cut ? ['Cut off'] : []),
        ...(limited ? limitNotes(sub, Date.now()) : []),
        ...(finished ? ['New reply'] : []),
      ]}{@const archivable = !sub.archived && !conversationRunning(sub)}{@const stand = rowStands({
        works: (!!reply && !reply.idleCompact) || goesOn(sub) || monitoredList.has(sub.id),
        waits: limited || (!reply && monitoredList.has(sub.id)),
        asks: asking,
        cut,
        ended: finished,
        failed: finished && failedReply(toldReply(sub.messages)),
      })}{@const since = stand && standsSince(sub)}{@const look = rowLook(
        stand,
        since,
      )}<li
        class={['subchat-row under', look.classes]}
        class:archivable
        class:on={shown}
      >
        {#if look.marked}<RowLights />{/if}<button
          class="subchat-item"
          class:current={shown}
          class:idle={!reply}
          aria-current={shown ? 'page' : undefined}
          aria-describedby={`subchat-uses-${sub.id} subchat-stands-${sub.id}`}
          aria-haspopup="menu"
          data-subchat={sub.id}
          title={[sub.title, ...notes].join(' · ')}
          aria-label={notes.length
            ? [sub.title, ...notes.map((note) => note.toLowerCase())].join(', ')
            : undefined}
          oncontextmenu={(event) => openConversationMenu(event, sub.id)}
          onkeydown={(event) => {
            if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10'))
              openConversationMenu(event, sub.id);
          }}
          onpointerdown={(event) => startTouchMenu(event, sub.id)}
          onpointermove={moveTouchMenu}
          onpointerup={cancelTouchMenu}
          onpointercancel={cancelTouchMenu}
          onclick={(event) => {
            if (longPressedConversation === sub.id) {
              event.preventDefault();
              longPressedConversation = undefined;
            } else openConversation(sub);
          }}
          ><ChatUses
            id={`subchat-uses-${sub.id}`}
            mark={uses.mark}
            color={uses.color}
            label={uses.label}
          />{#if stand && look.marked && appearance.settings.rows.mark.includes('badge')}<RowMark
              {stand}
              on
            />{/if}<RowTitle title={sub.title} {stand} marked={look.marked} />{#if limited}<LimitMark
              wait={limitWait(sub.messages[sub.messages.length - 1], sub.settings.provider)}
              class="conversation-limited"
            />{:else if goesOn(sub)}<Spinner
              size={14}
              class="conversation-running"
            />{:else if reply && !asking}{#if Number.isFinite(began)}<span
                class="conversation-running"
                aria-hidden="true">{toolElapsed(Math.max(0, clock.now - began))}</span
              >{:else}<Spinner size={14} class="conversation-running" />{/if}{/if}{#if stand}<RowEnd
              id={`subchat-stands-${sub.id}`}
              {stand}
              {since}
            />{/if}</button
        >{#if archivable}<button
            class="conversation-archive"
            title="Move to history"
            aria-label={`Move ${sub.title} to history`}
            onclick={() => archiveConversation(sub, true)}
            ><Archive size={14} aria-hidden="true" /></button
          >{/if}
      </li>{/each}
    {#each items as item (item.id)}{#if item.kind === 'chat'}{@const sub = conversationsById.get(
          item.id,
        )}{#if sub}{@const reply = sub.messages.find((m) => m.status === 'running')}{@const asking =
            !!reply && awaitingAnswer(reply)}{@const uses = rowUses(sub, reply)}{@const shown =
            chatShown(sub)}{@const started = reply ? Date.parse(reply.createdAt) : NaN}{@const stand =
            rowStands({ works: !!reply, asks: asking })}{@const since =
            stand && standsSince(sub)}{@const look = rowLook(stand, since)}<li
            class={['subchat-row under', look.classes]}
            class:on={shown}
          >
            {#if look.marked}<RowLights />{/if}<button
              class="subchat-item"
              class:current={shown}
              class:idle={!reply}
              aria-current={shown ? 'page' : undefined}
              aria-describedby={`subchat-uses-${sub.id} subchat-stands-${sub.id}`}
              data-subchat={sub.id}
              title={[sub.title, ...(asking ? ['Waiting for you'] : [])].join(' · ')}
              aria-label={asking ? `${sub.title}, waiting for you` : undefined}
              onclick={() => openWorkflowChat(sub.id)}
              ><ChatUses
                id={`subchat-uses-${sub.id}`}
                mark={uses.mark}
                color={uses.color}
                label={uses.label}
              />{#if stand && look.marked && appearance.settings.rows.mark.includes('badge')}<RowMark
                  {stand}
                  on
                />{/if}<RowTitle
                title={sub.title}
                {stand}
                marked={look.marked}
              />{#if reply && !asking}{#if Number.isFinite(started)}<span
                    class="conversation-running"
                    aria-hidden="true">{toolElapsed(Math.max(0, clock.now - started))}</span
                  >{:else}<Spinner
                    size={14}
                    class="conversation-running"
                  />{/if}{/if}{#if stand}<RowEnd
                  id={`subchat-stands-${sub.id}`}
                  {stand}
                  {since}
                />{/if}</button
            >
          </li>{/if}{:else}{@const run = workflows.summaries.get(item.id)}{#if run}{@const started =
            Date.parse(run.createdAt ?? '')}{@const shown = runShown(run.id)}{@const state =
            run.questions
              ? 'Waiting for you'
              : run.status === 'paused'
                ? 'Paused'
                : run.detail || 'Running'}{@const stand = rowStands({
            works: true,
            waits: run.status === 'paused',
            asks: !!run.questions,
          })}{@const look = rowLook(stand, undefined)}<li
            class={['subchat-row under', look.classes]}
            class:on={shown}
          >
            {#if look.marked}<RowLights />{/if}<button
              class="subchat-item"
              class:current={shown}
              aria-current={shown ? 'page' : undefined}
              title={`${run.title} · ${state}`}
              aria-label={`${run.title}, ${state.toLowerCase()}`}
              onclick={() => openWorkflow(run.id)}
              >{#if run.mode === 'dynamic'}<Target
                  size={13}
                  class="subchat-icon"
                  aria-hidden="true"
                />{:else}<Workflow size={13} class="subchat-icon" aria-hidden="true" />{/if}<RowTitle
                title={run.title}
                {stand}
                marked={look.marked}
              />{#if run.questions}<i class="conversation-waiting" aria-hidden="true"
                  ><MessageCircleQuestionMark size={14} aria-hidden="true" /></i
                >{:else if run.status === 'paused'}<CirclePause
                  size={14}
                  class="conversation-paused"
                  aria-hidden="true"
                />{:else if Number.isFinite(started)}<span
                  class="conversation-running"
                  aria-hidden="true">{toolElapsed(Math.max(0, clock.now - started))}</span
                >{:else}<Spinner size={14} class="conversation-running" />{/if}</button
            >
          </li>{/if}{/if}{/each}
  </ul>{/snippet}

<!-- What one of a chat's Sub-chats is: a chat or a sub-agent by the model and account it uses, as
     its row under the chat shows it, or a workflow. -->
{#snippet relatedMark(one: Related)}{#if one.kind === 'run'}{#if one.dynamic}<Target
        size={15}
        aria-hidden="true"
      />{:else}<Workflow size={15} aria-hidden="true" />{/if}{:else}{@const chat =
      one.kind === 'chat' ? conversationsById.get(one.chat) : undefined}{@const account =
      one.kind === 'agent' ? rowAccounts.get(one.connection ?? '') : undefined}{@const uses =
      one.kind === 'agent'
        ? one.model
          ? {
              mark: modelMark(one.provider, one.model),
              color: account?.color,
              label: [one.model, account?.name].filter(Boolean).join(' · '),
            }
          : undefined
        : chat &&
          rowUses(
            chat,
            chat.messages.find((m) => m.status === 'running'),
          )}{#if uses}<ChatUses
        id={`related-uses-${one.key}`}
        mark={uses.mark}
        color={uses.color}
        label={uses.label}
      />{:else}<Bot size={15} aria-hidden="true" />{/if}{/if}{/snippet}

{#snippet comparedMessage(chat: Conversation, m: Message)}<MessageView
    message={m}
    startedBy={chat.startedBy?.chatId}
    awaitsWork={awaitsWork(m)}
    onHold={m.status === 'running' ? pcHold(pcNow, chat.id, pcChatTitle) : undefined}
    underWay={m.status === 'running' ? pcActive(pcNow, chat.id) : undefined}
    holdChats={holdChats && { ...holdChats, self: chat.id }}
    questionDrafts={m.runId ? questionDrafts[m.runId] : undefined}
    idle={waitsForWork(m)}
    background={messageBackgroundWork(m, hostBackground[chat.id], {
      latest: m.id === latestReply(chat.messages),
    })}
    folder={chat.location?.path}
    agent={chat.settings}
    retry={() => {}}
    {openArtifact}
    openTimeReport={m.role === 'assistant' && m.status !== 'running'
      ? () => (timeReportOpen = { chat: chat.id, reply: m.id })
      : undefined}
    openScreen={(card) => openScreen(card.environmentId, card.id)}
    openPage={claudePagesInApp()
      ? (card) => openPage(activeId ?? chat.id, card, (m.settings ?? chat.settings).connectionId)
      : undefined}
  />{/snippet}

<!-- The next message's model and reasoning, chosen beside the send button. -->
<!-- `small` in a phone's composer, whose tools share one line: the model's mark in place of its
     name, and the reasoning's icon with its level. -->
{#snippet modelChoice(small = false)}<ChoicePicker
    bind:this={modelPicker}
    label="Model"
    iconOnly={small}
    title={small ? `Model · ${currentModel.name}` : undefined}
    value={selectedSettings.model}
    options={availableModels}
    disabled={!loaded ||
      readOnlyChat ||
      (desktop() && (locationPending || (!selectedLocation && !active)))}
    onchange={chooseModel}
  >
    {#snippet icon()}{#if selectedModelMark.line}<ModelMark
          mark={selectedModelMark}
          variant={small ? 'badge' : 'chip'}
        />{:else}<Cpu size={16} />{/if}{/snippet}
    {#snippet optionMark(option)}{@const mark = modelMarks.get(option.id)}{#if mark}<ModelMark
          {mark}
          variant="pill"
        />{/if}{/snippet}
  </ChoicePicker>{/snippet}

<!-- Its slider keeps to the send button's side, so that it stays under the pointer while the
     level's name beside that button grows and shrinks. -->
{#snippet reasoningChoice(small = false)}<ChoicePicker
    bind:this={reasoningPicker}
    label="Reasoning"
    iconOnly={small}
    title={small
      ? `Reasoning · ${persistent ? persistentName : reasoningName(selectedSettings.reasoning)}`
      : undefined}
    slider
    alignEnd
    value={reasoningChosen}
    options={reasoningOptions}
    disabled={!loaded ||
      readOnlyChat ||
      reasoningOptions.length < 2 ||
      (desktop() && (locationPending || (!selectedLocation && !active)))}
    onchange={chooseReasoning}
  >
    {#snippet icon()}{#if persistent}<InfinityMark size={16} />{:else if small}<ReasoningLevel
          level={reasoningLevels.indexOf(selectedSettings.reasoning)}
          levels={reasoningLevels.length - 1}
        />{:else}<Brain size={16} />{/if}{/snippet}
  </ChoicePicker>{/snippet}

{#if !desktop() && !paired}
  <WorkspaceLogin
    checking={(!loaded || relayRestorePending) && !storageError && !syncError}
    ready={loaded}
    {online}
    error={storageError || syncError}
    retry={() => {
      if (storageError) window.location.reload();
      else void restoreRelayConnection();
    }}
    login={(key) => pair(window.location.origin, key)}
  />
{:else}
<div
  class="app-shell"
  class:drawer-dragging={drawerDrag !== undefined}
  class:drawer-settling={drawerSettling}
  data-console={consoles || undefined}
  style:--sidebar-width={sidebarWidth ? `${sidebarWidth}px` : undefined}
  style:--drawer-progress={drawerDrag}
>
  {#if mobile}<button
      class="sidebar-backdrop"
      class:mobile-open={sidebarOpen}
      aria-label="Close conversation menu"
      inert={!sidebarOpen}
      onclick={() => toggleSidebar(false)}
    ></button>{/if}
  <aside
    class="sidebar"
    class:mobile-open={mobile && sidebarOpen}
    id="conversation-sidebar"
    bind:this={sidebarElement}
    inert={mobile && (!sidebarOpen || !!deletion)}
    role={mobile ? 'dialog' : undefined}
    aria-modal={mobile && sidebarOpen ? true : undefined}
    aria-label="Conversations"
  >
    {#if desktop()}<MessageFlights messages={pcMessages} flown={flownMessages} />{/if}
    <button
      class="icon-button mobile-close"
      aria-label="Close conversations"
      onclick={() => toggleSidebar(false)}><X size={20} /></button
    >
    <button
      class="brand"
      class:draggable-brand={desktop()}
      data-tauri-drag-region={desktop() ? 'deep' : undefined}
      onclick={() => {
        view = 'chat';
        sidebarOpen = false;
      }}
      aria-label="Back to conversation"
      title="Back to conversation"
    >
      <BrandMark />
      <span>agent<span class="brand-light">studio</span></span>
      {#if !desktop()}<span class="viewer-label">Viewer</span>{/if}
    </button>
    <div class="sidebar-modes">
      <div class="mode-switch" role="tablist" aria-label="Mode">
        <button
          id="mode-agent"
          role="tab"
          aria-selected={sidebarMode === 'agent'}
          aria-controls={sidebarMode === 'agent' ? 'sidebar-agent' : undefined}
          tabindex={sidebarMode === 'agent' ? 0 : -1}
          disabled={!loaded}
          onclick={() => void switchMode('agent')}
          onkeydown={modeKey}
          ><Bot size={15} aria-hidden="true" /><span class="mode-label">Agent</span
          >{#if pendingChats > 0}<span
              class="pending-chat-count"
              title="Pending chats"
              aria-hidden="true">{pendingChats}</span
            >{/if}</button
        ><button
          id="mode-workflow"
          role="tab"
          aria-selected={sidebarMode === 'workflow'}
          aria-controls={sidebarMode === 'workflow' ? 'sidebar-workflow' : undefined}
          tabindex={sidebarMode === 'workflow' ? 0 : -1}
          disabled={!loaded}
          onclick={() => void switchMode('workflow')}
          onkeydown={modeKey}
          ><Workflow size={15} aria-hidden="true" /><span class="mode-label">Workflow</span
          >{#if workflowsInProgress}<span
              class="nav-count"
              class:attention={workflowsWaiting}
              title={workflowsWaiting ? 'Waiting for you' : 'In progress'}
              aria-label={`${workflowsInProgress} in progress`}>{workflowsInProgress}</span
            >{/if}</button
        >
      </div>
      <span
        class="pending-chats-status"
        role="status"
        aria-live="polite"
        aria-label={`${pendingChats} pending chats`}>{pendingChats || ''}</span
      >
      {#if sidebarMode === 'workflow'}<button
          class="icon-button"
          onclick={() => newWorkflowChat()}
          aria-label="New workflow"
          title="New workflow"
          disabled={!loaded}><Plus size={15} /></button
        >{:else}<button
          class="icon-button"
          onclick={() => newChat()}
          aria-label="New conversation"
          title="New conversation (Ctrl+N)"
          aria-keyshortcuts="Control+N Meta+N"
          disabled={!loaded}><Plus size={15} /></button
        >{/if}
    </div>
    <label class="search"
      ><Search size={14} /><input
        aria-label={sidebarMode === 'workflow' ? 'Search workflows' : 'Search conversations'}
        placeholder={sidebarMode === 'workflow'
          ? 'Search workflows'
          : conversationScope === 'screens'
            ? 'Search screens'
            : 'Search conversations'}
        bind:value={query}
      />{#if query}<button
          class="icon-button"
          onclick={() => (query = '')}
          aria-label="Clear search"><X size={12} /></button
        >{/if}</label
    >
    <!-- Each mode's list fills the sidebar, however many chats or workflows there are. -->
    {#if sidebarMode === 'workflow'}<div
        id="sidebar-workflow"
        class="conversation-list workflow-browser"
        role="tabpanel"
        aria-labelledby="mode-workflow"
      >
      <ul id="sidebar-workflows" class="workflow-list" aria-label="Workflows">
          {#each listedWorkflows as { summary, run } (summary.id)}{@const shown = workflowOnScreen(
              summary.id,
            )}{@const started = Date.parse(run?.createdAt ?? '')}{@const subchats =
              subchatsShown === 'off'
                ? noSubchats
                : (subchatPlaces.byWorkflow.get(summary.id) ?? noSubchats)}{@const folded =
              !!foldedSubchats[`workflow:${summary.id}`]}<li>
              <div
                class="conversation-row"
                class:nested={subchats.length > 0}
                class:folded={subchats.length > 0 && folded}
              ><button
                class={[
                  'conversation-item workflow-item',
                  rowStands({
                    works: !!run && runActive(run.status),
                    asks: !!run && runActive(run.status) && !!run.questions,
                  }),
                ]}
                class:current={shown}
                aria-current={shown ? 'page' : undefined}
                title={summary.title}
                onclick={() => openWorkflow(summary.id)}
                >{#if summary.mode === 'dynamic'}<Target
                    size={13}
                    aria-hidden="true"
                  />{:else}<Workflow size={13} aria-hidden="true" />{/if}<span>{summary.title}</span
                >{#if run && runActive(run.status)}{#if run.questions}<i
                      class="conversation-waiting"
                      role="img"
                      aria-label="Waiting for you"
                      ><MessageCircleQuestionMark size={14} aria-hidden="true" /></i
                    >{:else if run.status === 'paused'}<CirclePause
                      size={14}
                      class="conversation-paused"
                      aria-label="Paused"
                    />{:else if Number.isFinite(started)}<span
                      class="conversation-running"
                      aria-hidden="true">{toolElapsed(Math.max(0, clock.now - started))}</span
                    >{/if}{/if}</button
              >{#if subchats.length}{@render subchatToggle(
                  `workflow:${summary.id}`,
                  summary.title,
                  folded,
                )}{/if}</div>
              {#if subchats.length && !folded}{@render subchatRows(subchats, summary.title)}{/if}
            </li>{:else}<li>
              <SidebarEmpty
                icon={query ? SearchX : Workflow}
                title={query ? 'No matches' : 'No workflows'}
              />
            </li>{/each}
      </ul>
    </div>{:else}<div
        id="sidebar-agent"
        class="sidebar-panel"
        role="tabpanel"
        aria-labelledby="mode-agent"
      >
    <div class="conversation-tabs" role="tablist" aria-label="Conversations and screens">
      {#each conversationGroups as group}
        <button
          id={`conversation-tab-${group.id}`}
          role="tab"
          aria-selected={conversationScope === group.id}
          aria-controls={`conversation-panel-${group.id}`}
          tabindex={conversationScope === group.id ? 0 : -1}
          onclick={() => (conversationScope = group.id as 'active' | 'history')}
          onkeydown={conversationTabKey}
          ><span>{group.name}</span><span class="conversation-tab-count">{group.count}</span
          ></button
        >
      {/each}
      <button
        id="conversation-tab-screens"
        role="tab"
        aria-selected={conversationScope === 'screens'}
        aria-controls="conversation-panel-screens"
        aria-label="Screens"
        title="Screens"
        tabindex={conversationScope === 'screens' ? 0 : -1}
        onclick={() => (conversationScope = 'screens')}
        onkeydown={conversationTabKey}
        ><LayoutDashboard size={14} class="tab-icon" aria-hidden="true" /><span class="tab-label"
          >Screens</span
        >{#if screensChecked}<span class="conversation-tab-count">{screenCount}</span>{/if}</button
      >
    </div>
    <div class="conversation-list" {@attach namesSlant && placesNames}>
      {#each conversationGroups as group}
        <div
          id={`conversation-panel-${group.id}`}
          class="conversation-section"
          role="tabpanel"
          tabindex="0"
          aria-labelledby={`conversation-tab-${group.id}`}
          hidden={conversationScope !== group.id}
          data-order-space={group.id === 'active' ? 'computers' : undefined}
        >
          {#if group.id === 'active' && listedSnoozes.length}<section
              class="snoozed-chats snoozed-list"
              aria-labelledby="snoozed-heading"
            >
              <h2 id="snoozed-heading" class="snoozed-heading">
                <AlarmClock size={13} aria-hidden="true" />Snoozed
              </h2>
              {#each listedSnoozes as c (c.id)}{@const location = conversationLocation(
                  c,
                  workspace.fleet,
                  installation,
                )}{@const current = chatShown(c)}
                <div class="snoozed-chat" class:current role="group" aria-label={c.title}>
                  <span class="snoozed-title" title={c.title}
                    >{#if location?.path}<FolderIcon
                        icon={folderIconOf(iconsByFolder, location)?.icon}
                        size={13}
                      />{:else}<MessageCircle size={13} aria-hidden="true" />{/if}<span
                      >{c.title}</span
                    ></span
                  >
                  <div class="snoozed-actions">
                    <button
                      class="snoozed-open"
                      title="Open"
                      aria-label="Open"
                      aria-current={current ? 'page' : undefined}
                      onclick={() => openCard(c)}
                      ><MessageSquare size={14} aria-hidden="true" /></button
                    >
                    <button
                      title="Snooze again"
                      aria-label="Snooze again"
                      onclick={(event) => leaveSnoozed(event, c, true)}
                      ><AlarmClock size={14} aria-hidden="true" /></button
                    >
                    <button
                      title="Close"
                      aria-label="Close"
                      onclick={(event) => leaveSnoozed(event, c, false)}
                      ><X size={14} aria-hidden="true" /></button
                    >
                  </div>
                </div>
              {/each}
            </section>{/if}
          {#if group.id === 'active' && listedResets.length}<section
              class="snoozed-chats reset-chats"
              aria-labelledby="reset-heading"
            >
              <h2 id="reset-heading" class="snoozed-heading">
                <TimerReset size={13} aria-hidden="true" />Limit reset
              </h2>
              {#each listedResets as c (c.id)}{@const location = conversationLocation(
                  c,
                  workspace.fleet,
                  installation,
                )}{@const current = chatShown(c)}
                <div class="snoozed-chat" class:current role="group" aria-label={c.title}>
                  <span class="snoozed-title" title={c.title}
                    >{#if location?.path}<FolderIcon
                        icon={folderIconOf(iconsByFolder, location)?.icon}
                        size={13}
                      />{:else}<MessageCircle size={13} aria-hidden="true" />{/if}<span
                      >{c.title}</span
                    ></span
                  >
                  <div class="snoozed-actions">
                    <button
                      title="Open"
                      aria-label="Open"
                      aria-current={current ? 'page' : undefined}
                      onclick={() => openCard(c)}
                      ><MessageSquare size={14} aria-hidden="true" /></button
                    >
                    <button
                      class="reset-continue"
                      title="Continue"
                      aria-label="Continue"
                      onclick={(event) => leaveReset(event, c, true)}
                      ><Play size={14} aria-hidden="true" /></button
                    >
                    <button
                      title="Dismiss"
                      aria-label="Dismiss"
                      onclick={(event) => leaveReset(event, c, false)}
                      ><X size={14} aria-hidden="true" /></button
                    >
                  </div>
                </div>
              {/each}
            </section>{/if}
          {#if group.id === 'active' && listedRuns.length}<section
              class="running-workflows"
              aria-labelledby="running-workflows-heading"
            >
              <h2 id="running-workflows-heading" class="snoozed-heading">
                <Workflow size={13} aria-hidden="true" />Workflows
              </h2>
              {#each listedRuns as s (s.id)}{@const started = Date.parse(
                  s.createdAt ?? '',
                )}{@const shown = runShown(s.id)}{@const state = s.questions
                  ? 'Waiting for you'
                  : s.status === 'paused'
                    ? 'Paused'
                    : s.detail || 'Running'}{@const subchats =
                  subchatsShown === 'off'
                    ? noSubchats
                    : (subchatPlaces.byRun.get(s.id) ?? noSubchats)}{@const folded =
                  !!foldedSubchats[`run:${s.id}`]}
                <div
                  class="conversation-row"
                  class:nested={subchats.length > 0}
                  class:folded={subchats.length > 0 && folded}
                >
                  <button
                    class={[
                      'conversation-item workflow-run-item',
                      rowStands({ works: true, asks: !!s.questions }),
                    ]}
                    class:current={shown}
                    aria-current={shown ? 'page' : undefined}
                    title={`${s.title} · ${state}`}
                    aria-label={`${s.title}, ${state.toLowerCase()}`}
                    onclick={() => openWorkflow(s.id)}
                    >{#if s.mode === 'dynamic'}<Target
                        size={13}
                        aria-hidden="true"
                      />{:else}<Workflow size={13} aria-hidden="true" />{/if}<span>{s.title}</span
                    >{#if s.questions}<i class="conversation-waiting" aria-hidden="true"
                        ><MessageCircleQuestionMark size={14} aria-hidden="true" /></i
                      >{:else if s.status === 'paused'}<CirclePause
                        size={14}
                        class="conversation-paused"
                        aria-hidden="true"
                      />{:else if Number.isFinite(started)}<span
                        class="conversation-running"
                        aria-hidden="true">{toolElapsed(Math.max(0, clock.now - started))}</span
                      >{:else}<Spinner size={14} class="conversation-running" />{/if}</button
                  >{#if subchats.length}{@render subchatToggle(`run:${s.id}`, s.title, folded)}{/if}
                </div>
                {#if subchats.length && !folded}{@render subchatRows(subchats, s.title)}{/if}
              {/each}
            </section>{/if}
          {#if group.pinned.length}<section
              class="pinned-chats"
              aria-labelledby={`pinned-heading-${group.id}`}
            >
              <h2 id={`pinned-heading-${group.id}`} class="snoozed-heading">
                <Pin size={13} aria-hidden="true" />Pinned
              </h2>
              <div class="pinned-conversations" data-order-space="pinned">
                {#each group.pinned as pinned (pinned.conversation.id)}{@render conversationRow(
                    pinned.conversation,
                    pinned,
                  )}{/each}
              </div>
            </section>{/if}
          {#each group.sections as section}
            {@const sectionKey = `${group.id}/${section.id}`}
            <div
              class={section.kind === 'computer' ? 'conversation-computer' : 'conversation-session'}
              aria-label={section.kind === 'computer'
                ? `${section.name} ${group.name.toLowerCase()} chats`
                : section.detail}
              data-order={section.kind === 'computer' ? section.id : undefined}
              data-order-space="folders"
            >
              {#if section.kind === 'computer'}<div class="computer-group-row">
                  <button
                    class="computer-group-toggle"
                    title={section.name}
                    aria-expanded={!collapsedGroups[sectionKey]}
                    data-order-handle
                    aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
                    {...headingHandlers(section.name)}
                    onclick={(event) => {
                      if (!heldHeading(event))
                        collapsedGroups[sectionKey] = !collapsedGroups[sectionKey];
                    }}
                    ><Laptop size={13} /><span>{section.name}</span
                    >{#if !computerOnline(section.id)}<small class="computer-offline">Offline</small
                      >{/if}<ChevronRight
                      size={12}
                      class={!collapsedGroups[sectionKey] ? 'expanded-chevron' : ''}
                    /></button
                  >
                  <button
                    class="computer-new-chat"
                    title={`New conversation on ${section.name}`}
                    aria-label={`New conversation on ${section.name}`}
                    disabled={!loaded ||
                      selectingLocation ||
                      !computers.some((c) => c.id === section.id)}
                    onclick={() => newChat(undefined, undefined, undefined, section.id)}
                    ><Plus size={14} /></button
                  >
                </div>
              {:else}<div class="session-group-row">
                  <button
                    class="session-group-toggle"
                    title={section.detail}
                    aria-expanded={!collapsedGroups[sectionKey]}
                    onclick={() => (collapsedGroups[sectionKey] = !collapsedGroups[sectionKey])}
                    >{#if section.kind === 'session'}<RotateCcwClock
                        size={13}
                        aria-hidden="true"
                      />{:else}<CalendarDays size={13} aria-hidden="true" />{/if}<span
                      >{section.name}</span
                    ><ChevronRight
                      size={12}
                      class={!collapsedGroups[sectionKey] ? 'expanded-chevron' : ''}
                    /></button
                  >
                </div>{/if}
              {#if !collapsedGroups[sectionKey]}{#each section.folders as folder}
                  {@const folderKey = `${sectionKey}/${folder.id}`}
                  <div
                    class="conversation-folder"
                    aria-label={folder.detail}
                    data-order={folder.id}
                  >
                    <div class="folder-group-row">
                      <button
                        class="folder-group-toggle"
                        title={folder.detail}
                        aria-expanded={!collapsedGroups[folderKey]}
                        data-order-handle
                        aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
                        {...headingHandlers(folder.name)}
                        onclick={(event) => {
                          if (!heldHeading(event))
                            collapsedGroups[folderKey] = !collapsedGroups[folderKey];
                        }}
                        >{#if folder.location?.path}<FolderIcon
                            icon={folderIconOf(iconsByFolder, folder.location)?.icon}
                            size={14}
                          />{:else}<MessageCircle
                            size={14}
                          />{/if}<span>{folder.name}</span
                        >{#if section.kind !== 'computer' && section.computers > 1}<small
                            class="folder-computer">{folder.computerName}</small
                          >{/if}<ChevronRight
                          size={12}
                          class={!collapsedGroups[folderKey] ? 'expanded-chevron' : ''}
                        /></button
                      >
                      <button
                        class="folder-new-chat"
                        title={folder.location?.path
                          ? `New conversation in ${folder.name}`
                          : 'New standalone conversation'}
                        aria-label={folder.location?.path
                          ? `New conversation in ${folder.name} on ${folder.computerName}`
                          : `New standalone conversation on ${folder.computerName}`}
                        disabled={!loaded || selectingLocation || !folder.location}
                        onclick={() => newChat(undefined, undefined, folder.location)}
                        ><Plus size={14} /></button
                      >
                    </div>
                    {#if !collapsedGroups[folderKey]}<div
                        class="folder-conversations"
                        data-order-space="chats"
                      >
                        {#each folder.scratches as s (s.id)}{@const current =
                            !activeId && scratchId === s.id && view === 'chat'}
                          <div class="conversation-row">
                            <button
                              class="scratch-item"
                              class:current
                              aria-current={current ? 'page' : undefined}
                              aria-haspopup="menu"
                              aria-label={`Unsent draft: ${s.title}`}
                              oncontextmenu={(event) => openConversationMenu(event, s.id, true)}
                              onkeydown={(event) => {
                                if (
                                  event.key === 'ContextMenu' ||
                                  (event.shiftKey && event.key === 'F10')
                                )
                                  openConversationMenu(event, s.id, true);
                              }}
                              onpointerdown={(event) => startTouchMenu(event, s.id, true)}
                              onpointermove={moveTouchMenu}
                              onpointerup={cancelTouchMenu}
                              onpointercancel={cancelTouchMenu}
                              onclick={(event) => {
                                if (longPressedConversation === s.id) {
                                  event.preventDefault();
                                  longPressedConversation = undefined;
                                } else openScratch(s);
                              }}
                              title={`Unsent draft · ${s.title}`}
                              ><PenLine size={13} aria-hidden="true" /><span>{s.title}</span
                              ></button
                            ><button
                              class="conversation-archive"
                              title="Discard draft"
                              aria-label={`Discard draft: ${s.title}`}
                              onclick={(event) => archiveRow(event, s)}
                              ><Archive size={14} aria-hidden="true" /></button
                            >
                          </div>{/each}
                        {#each folder.conversations as c}{@render conversationRow(c)}{/each}
                      </div>{/if}
                  </div>
                {/each}{/if}
            </div>
          {:else}{#if !group.pinned.length && (group.id !== 'active' || (!listedSnoozes.length && !listedResets.length && !listedRuns.length))}<SidebarEmpty
                icon={query ? SearchX : group.id === 'active' ? MessageSquare : HistoryIcon}
                title={query
                  ? 'No matches'
                  : group.id === 'active'
                    ? 'No active conversations'
                    : 'No conversations in History'}
              />{/if}{/each}
        </div>
      {/each}
      <div
        id="conversation-panel-screens"
        class="conversation-section"
        role="tabpanel"
        tabindex="0"
        aria-labelledby="conversation-tab-screens"
        hidden={conversationScope !== 'screens'}
      >
        {#if screenSections.length}<ScreenTree
            sections={screenSections}
            groups={shelvedGroups}
            screens={shelvedScreens}
            bind:collapsed={collapsedGroups}
            searching={!!query.trim()}
            current={view === 'screen' ? openedScreen?.id : undefined}
            open={(screen) => openScreen(screen.environmentId, screen.id)}
            regroup={regroupOnHost}
            fail={(message) => (notice = message)}
          />{:else if screensLoading}<p class="sidebar-empty">Reading screens…</p>{:else}<SidebarEmpty
            icon={query ? SearchX : LayoutDashboard}
            title={query ? 'No matches' : 'No screens'}
          />{/if}
        {#each screenProblems as problem (problem.host)}<p class="sidebar-empty screen-problem">
            Could not read the screens of {problem.name}: {problem.error}
          </p>{/each}
      </div>
    </div>
    </div>{/if}
    <div class="sidebar-tools">
      {#if desktop() && resources.current && resourceStyle === 'bars'}<ResourceTracker
          usage={resources.current}
          open={() => (resourcesOpen = true)}
        />{/if}
      {#if appUpdate?.phase === 'ready' || appUpdate?.phase === 'installing'}<button
          class="update-button"
          disabled={restartingForUpdate || !!restartBlocked(appUpdate)}
          title={restartBlocked(appUpdate) ?? `Version ${appUpdate.version} is ready.`}
          onclick={restartFromSidebar}
          ><RefreshCw size={14} aria-hidden="true" /><span
            >{restartingForUpdate || appUpdate.phase === 'installing'
              ? 'Restarting…'
              : 'Restart to update'}</span
          ></button
        >{/if}
      <!-- Always there on the desktop (requested 2026-11-26), in the warning colour while chats
           wait on this computer and in the color of work while a measurement runs. -->
      {#if desktop() && resources.current && (resourceStyle === 'compact' || resourceStyle === 'button')}<ResourceTracker
          usage={resources.current}
          variant={resourceStyle}
          open={() => (resourcesOpen = true)}
        />{/if}
      {#if desktop()}<button
          class="icon-button pc-button"
          class:pc-reserved={pcShown}
          class:measuring={pcShown && pcReservations[0]?.phase === 'open'}
          aria-label={pcTitle}
          title={pcTitle}
          onclick={() => (reservationsOpen = true)}
          ><GaugeMark
            size={17}
            reading={pcShown && pcReservations[0]?.phase === 'open' ? 'measuring' : 'still'}
          /></button
        >{/if}
      <button
        class="icon-button costs-button"
        class:active={view === 'costs'}
        aria-label="Cost report"
        aria-pressed={view === 'costs'}
        title={view === 'costs' ? 'Back to conversation' : 'Cost report'}
        onclick={() => {
          view = view === 'costs' ? 'chat' : 'costs';
          sidebarOpen = false;
        }}><ChartNoAxesColumn size={17} aria-hidden="true" /></button
      >
      <button
        class="icon-button connections-button"
        class:active={view === 'connections'}
        aria-label="Connections"
        aria-pressed={view === 'connections'}
        title={view === 'connections' ? 'Back to conversation' : 'Connections'}
        onclick={() => {
          view = view === 'connections' ? 'chat' : 'connections';
          sidebarOpen = false;
        }}><Plug size={17} aria-hidden="true" /></button
      >
      <button
        class="icon-button settings-button"
        class:active={view === 'settings'}
        aria-label="Settings"
        aria-pressed={view === 'settings'}
        title={view === 'settings' ? 'Back to conversation' : 'Settings'}
        onclick={() => {
          view = view === 'settings' ? 'chat' : 'settings';
          sidebarOpen = false;
        }}><Settings size={17} aria-hidden="true" /></button
      >
      {#if desktop() && installation && !installation.server}<button
          class="icon-button shutdown-toggle"
          aria-label="Shut down when chats finish"
          aria-pressed={shutdown.on}
          title={shutdownTitle}
          onclick={toggleShutdown}><Power size={17} aria-hidden="true" /></button
        >{/if}
      {#if !desktop()}<BrowserStatus showConnection={false} compactInstall />{/if}
    </div>
    <SidebarResize onresize={(width) => (sidebarWidth = width)} />
  </aside>

  <main class="main-area" inert={mobile && sidebarOpen}>
    <WindowTitlebar
      title={viewTitle}
      onerror={(message) => (notice = message)}
      onmenu={() => toggleSidebar(true)}
      beforeclose={saveDraftsNow}
    />
    {#if storageError}<div class="error-banner" role="alert">
        <CircleAlert size={17} />{storageError}
      </div>{/if}
    {#if appNotAnswering}<div class="error-banner" role="alert">
        <CircleAlert size={17} />Agent Studio stopped answering this window.<button
          class="text-button"
          onclick={() => window.location.reload()}>Reload window</button
        >
      </div>{/if}
    {#if notice}<div class="notice" role="status">
        <span>{notice}</span><button
          class="icon-button"
          aria-label="Dismiss notification"
          onclick={() => (notice = '')}><X size={16} /></button
        >
      </div>{/if}
    {#if !desktop()}<BrowserStatus
        {paired}
        error={syncError}
        connect={() => (view = 'connections')}
        showInstallButton={false}
      />{/if}

    {#if view === 'chat'}
      <div
        class="chat-workspace card-layout"
        class:has-side-panel={shownArtifact?.mode === 'panel' || subagentShown}
        class:graph-first={graphFirst}
        class:chat-open={graphFirst && workflowChatShown}
        bind:clientWidth={chatWorkspaceWidth}
        {@attach measureRoom}
      >
        {#if comparisonGrid && activeComparison}{@const comparison = activeComparison}<section
            id="chat-area"
            class="chat-layout"
            aria-label="Chat"
          >
            <ComparisonView
              {comparison}
              title={active?.title ?? ''}
              folder={comparison.location?.path ? folderName(comparison.location.path) : undefined}
              runs={comparedRuns}
              canApply={comparison.isolation === 'worktree' &&
                !!comparison.picked &&
                !comparison.removed &&
                madeHere(comparison)}
              canRemove={comparison.isolation === 'worktree' &&
                !comparison.removed &&
                madeHere(comparison)}
              message={comparedMessage}
              open={openComparisonRun}
              pick={(id) => pickRun(comparison.id, id)}
              start={startWaitingRun}
              apply={() => (comparisonDialog = { id: comparison.id, kind: 'apply' })}
              removeWorktrees={() => (comparisonDialog = { id: comparison.id, kind: 'remove' })}
            />
          </section>{:else}<section
          id="chat-area"
          class="chat-layout"
          class:workflow-chat-card={graphFirst}
          class:closed={graphFirst && !workflowChatShown}
          style:--chat-card-width={graphFirst && chatCardWidth ? `${chatCardWidth}px` : undefined}
          aria-label="Chat"
          ondragenter={(event) => {
            if (hasDraggedFiles(event)) {
              event.preventDefault();
              imageDragDepth++;
            }
          }}
          ondragover={dragImagesOver}
          ondragleave={() => (imageDragDepth = Math.max(0, imageDragDepth - 1))}
          ondrop={dropImages}
        >
          {#if imageDragDepth > 0}
            <div class="image-drop-overlay" role="status">
              <div>
                <Paperclip size={28} aria-hidden="true" />
                <strong
                  >{!imagesSupported
                    ? 'Images are unavailable for this agent'
                    : imagesLoading
                      ? 'Reading images…'
                      : 'Drop images to attach'}</strong
                >
              </div>
            </div>
          {/if}
          {#if activeWorkflow && !chatWorkflow && !readOnlyChat}<div
              class="workflow-banner"
              role="note"
            >
              <Workflow size={14} aria-hidden="true" /><span
                >Workflow · <strong>{activeWorkflow.title}</strong></span
              ><button class="text-button" onclick={() => openWorkflow(activeWorkflow.id)}
                >Open workflow</button
              >
            </div>{/if}
          {#if activeComparison && !comparisonGrid}{@const comparison = activeComparison}<div
              class="workflow-banner comparison-banner"
              role="note"
            >
              <Columns3 size={14} aria-hidden="true" /><span
                >Run {comparison.runs.findIndex((run) => run.conversationId === activeId) + 1} of {comparison
                  .runs.length}</span
              ><button class="text-button" onclick={() => openComparison(comparison)}
                >Back to comparison</button
              >
            </div>{/if}
          {#if active && activeStarter}{@const starter = activeStarter}<div
              class="workflow-banner starter-banner"
              role="note"
            >
              <CornerDownRight size={14} aria-hidden="true" /><span
                >{active.startedBy?.apart ? 'Started by' : 'Sub-chat of'}
                <strong>{starter.title}</strong></span
              ><button class="text-button" onclick={() => openConversation(starter)}
                >Open chat</button
              >
            </div>{/if}
          <div
            class="chat-toolbar"
            class:larger-text={appearance.textScale > 1.1}
            aria-label="Conversation settings"
          >
            <div class="chat-configuration">
              <div class="chat-setting computer-setting">
                <ChoicePicker
                  label="Computer"
                  title={active ? 'Fixed for this conversation' : undefined}
                  value={selectedComputerId}
                  options={[
                    ...computers.map((c) => ({
                      id: c.id,
                      name: c.name,
                      detail: !computerOnline(c.id)
                        ? c.wsl
                          ? `Offline · On ${c.hostName}`
                          : 'Offline'
                        : c.wsl
                          ? `On ${c.hostName}`
                          : undefined,
                    })),
                    ...(selectedComputerId && !selectedComputer
                      ? [{ id: selectedComputerId, name: 'Unavailable computer' }]
                      : []),
                  ]}
                  disabled={!loaded ||
                    activeRunning ||
                    selectingLocation ||
                    !!active ||
                    !!startingHere}
                  onchange={chooseComputer}
                >
                  {#snippet icon()}<Laptop size={16} />{/snippet}
                </ChoicePicker>
                {#if selectedComputerOffline}<span class="setting-badge">Offline</span>{/if}
              </div>
              <div class="chat-setting folder-setting">
                <ChoicePicker
                  label="Folder"
                  title={selectedFolder
                    ? selectedFolder.path || 'Standalone chat without a project folder'
                    : undefined}
                  value={selectedFolder
                    ? selectedFolder.path
                      ? locationKey(selectedFolder)
                      : 'standalone'
                    : 'browse'}
                  options={[
                    ...(standaloneChoice
                      ? [{
                          id: 'standalone',
                          name: 'Standalone',
                          title: 'Standalone chat without a project folder',
                        }]
                      : []),
                    ...savedLocations.filter((l) => l.path).map((l) => ({
                      id: locationKey(l),
                      name: folderName(l.path),
                      detail:
                        workspace.fleet.environments.find((e) => e.id === l.environmentId)?.name ??
                        'Environment',
                      title: l.path,
                    })),
                    ...(selectedFolder?.path &&
                    !savedLocations.some((l) => locationKey(l) === locationKey(selectedFolder))
                      ? [
                          {
                            id: locationKey(selectedFolder),
                            name: selectedFolder.path
                              ? folderName(selectedFolder.path)
                              : 'Standalone',
                            title:
                              selectedFolder.path || 'Standalone chat without a project folder',
                          },
                        ]
                      : []),
                    { id: 'browse', name: 'Browse folders…' },
                  ]}
                  disabled={!loaded ||
                    !selectedComputer ||
                    activeRunning ||
                    selectingLocation ||
                    !!active ||
                    !!startingHere}
                  onchange={(id) => {
                    if (active) return;
                    if (id === 'standalone' && standaloneChoice) {
                      void chooseLocation(standaloneChoice, true).catch((e) => (notice = String(e)));
                      return;
                    }
                    const location = savedLocations.find((l) => locationKey(l) === id);
                    if (location) void chooseLocation(location).catch((e) => (notice = String(e)));
                    else folderBrowserOpen = true;
                  }}
                >
                  {#snippet icon()}
                    {#if selectedFolder && !selectedFolder.path}<MessageCircle
                        size={16}
                      />{:else}<FolderIcon
                        icon={folderIconOf(iconsByFolder, selectedFolder)?.icon}
                        size={16}
                      />{/if}
                  {/snippet}
                  {#snippet optionIcon(option)}
                    {#if option.id === 'standalone'}<MessageCircle
                        size={16}
                      />{:else if option.id === 'browse'}<FolderSearch
                        size={16}
                      />{:else}<FolderIcon
                        icon={folderChoiceIcons.get(option.id)}
                        size={16}
                      />{/if}
                  {/snippet}
                </ChoicePicker>
              </div>
              <div class="chat-setting agent-setting">
                <ChoicePicker
                  bind:this={agentPicker}
                  label="Agent"
                  title={`${
                    active
                      ? switchableConnections.length
                        ? 'Another account applies to the next message. '
                        : 'Fixed for this conversation. '
                      : balanceCandidates.length > 1
                        ? 'Account chosen by usage. '
                        : ''
                  }${selectedSettings.planMode ? 'Plan mode: proposes changes before making them.' : 'Full access: tools run without approval prompts.'}`}
                  bind:open={agentPickerOpen}
                  value={selectedAgentOption}
                  options={agentOptions}
                  width={listedColumns.length
                    ? quotaBarsWidth(listedColumns.length) + 312 * appearance.textScale
                    : undefined}
                  asideWidth={quotaBarsWidth(listedColumns.length)}
                  fallbackToFirst={false}
                  placeholder={agentOptions.length ? 'Select agent' : 'No agents'}
                  disabled={!loaded ||
                    readOnlyChat ||
                    selectingLocation ||
                    !!startingHere ||
                    (desktop() && !selectedLocation && !active) ||
                    (!!active && !switchableConnections.length)}
                  onchange={chooseAgent}
                >
                  {#snippet icon()}{#if selectedAccount}<AccountMark
                        glyph={selectedAccount.mark}
                        color={selectedAccount.color}
                        size="chip"
                      />{:else}<Bot size={16} />{/if}{/snippet}
                  {#snippet optionAside(option, stacked)}{@const usage = listedUsage(option.id)}{#if usage}<QuotaBars
                        {...usage}
                        columns={stacked ? undefined : listedColumns}
                      />{/if}{/snippet}
                </ChoicePicker>
              </div>
              <!-- A chat a workflow runs has no composer to hold them. -->
              {#if readOnlyChat}<div class="chat-setting">{@render modelChoice()}</div>
                <div class="chat-setting">{@render reasoningChoice()}</div>{/if}
            </div>
            {#key activeId}<ToolbarActions badge={contextBadge}>
              {#if active && !active.archived && !readOnlyChat && !chatWorkflow}<button
                  class="icon-button"
                  disabled={activeRunning}
                  onclick={() => archiveOpenChat()}
                  title="Move to history"
                  aria-label="Move to history"><Archive size={16} /></button
                >{/if}
              {#if active && !readOnlyChat && !chatWorkflow}{@const snoozed = !!snoozeOf(active)}<button
                  class="icon-button snooze-toggle"
                  disabled={activeRunning}
                  aria-pressed={snoozed}
                  onclick={toggleOpenSnooze}
                  title={snoozed ? 'Cancel snooze' : 'Snooze until the app restarts'}
                  aria-label="Snooze"><AlarmClock size={16} /></button
                >{/if}
              {#if active && !readOnlyChat && !chatWorkflow}{@const chat = active}{@const pinned =
                  pinsByChat.has(chat.id)}<button
                  class="icon-button pin-toggle"
                  aria-pressed={pinned}
                  onclick={() => togglePin(chat)}
                  title={pinned ? 'Unpin' : 'Pin'}
                  aria-label="Pin"><Pin size={16} /></button
                >{/if}
              {#if workflowFromChatShown && active}{@const chat = active}<div class="workflow-from-chat">
                  <button
                    class="icon-button"
                    disabled={activeRunning || makingWorkflow}
                    aria-haspopup="menu"
                    aria-expanded={workflowMenu}
                    title="Make a workflow"
                    aria-label="Make a workflow"
                    onclick={() => (workflowMenu = !workflowMenu)}><Workflow size={16} /></button
                  >
                  {#if workflowMenu}<div class="menu workflow-from-menu" role="menu" aria-label="Make a workflow">
                      <button role="menuitem" onclick={() => void workflowFromChat(chat, 'workflow')}
                        ><Workflow size={15} aria-hidden="true" />Static</button
                      ><button
                        role="menuitem"
                        disabled={!dynamicFromChat}
                        onclick={() => void workflowFromChat(chat, 'mission')}
                        ><Target size={15} aria-hidden="true" />Dynamic</button
                      >
                    </div>{/if}
                </div>{/if}
              {#if active && !readOnlyChat}<button
                  class="icon-button"
                  disabled={forking || imagesLoading || forkPoint(active) < 0}
                  onclick={() => active && void forkChat(active.id)}
                  title="Fork conversation"
                  aria-label="Fork conversation"><GitFork size={16} /></button
                >{/if}
              {#if relatedShown}<ChoicePicker
                  label="Sub-chats"
                  iconOnly
                  alignEnd
                  searchable
                  heading="Search sub-chats"
                  width={420 * appearance.textScale}
                  value={relatedChosen}
                  placeholder="Sub-chats"
                  fallbackToFirst={false}
                  options={relatedOptions}
                  bind:open={relatedOpen}
                  onchange={openRelated}
                >
                  {#snippet icon()}<ListTree size={16} />{/snippet}
                  {#snippet optionMark(option)}{@const one = relatedByKey.get(
                      option.id,
                    )}{#if one}<span class="related-mark" class:within={one.within}
                        >{@render relatedMark(one)}</span
                      >{/if}{/snippet}
                </ChoicePicker>{/if}
              {#if active?.messages.some((m) => m.role === 'assistant' && m.status !== 'running')}<button
                  class="icon-button"
                  title="Time report"
                  aria-label="Time report"
                  onclick={() => active && (timeReportOpen = { chat: active.id })}
                  ><ChartNoAxesGantt size={16} /></button
                >{/if}
              <button
                class="icon-button context-button"
                title={contextBadge ? `Model context · ${contextBadgeNote}` : 'Model context'}
                aria-label="Model context"
                aria-describedby={contextBadge ? 'context-badge-note' : undefined}
                disabled={!loaded || locationPending || (desktop() && !selectedLocation && !active)}
                onclick={async () => {
                  await saveQueue;
                  contextOpen = true;
                }}
                ><BookOpen size={16} />{#if contextBadge}<span
                    class="context-badge"
                    class:cut={contextBadge === 'danger'}
                    aria-hidden="true"
                  ></span><span id="context-badge-note" hidden>{contextBadgeNote}</span>{/if}</button
              >
              <button
                class="icon-button"
                onclick={() => (editorOpen = true)}
                disabled={!loaded || activeRunning || readOnlyChat}
                title="Chat instructions"
                aria-label="Chat instructions"><SlidersHorizontal size={16} /></button
              >
            </ToolbarActions>{/key}
            {#if graphFirst && chatWorkflow}<button
                class="icon-button card-close"
                title="Close"
                aria-label="Close the chat"
                onclick={() => chatWorkflow && (workflowChatOpen[chatWorkflow] = false)}
                ><X size={16} /></button
              >{/if}
          </div>
          {#if accountSwitchPending || nextReplyChanged}
            <p class="next-reply-settings" role="status">
              {persistentReply ? 'Next reply' : 'Next message'}: {#if accountSwitchPending}<span
                  class="account-dot"
                  style:--account-color={connectionColor(selectedSettings.connectionId)}
                  aria-hidden="true"
                ></span>{accountName(workspace.fleet, selectedSettings.connectionId) ?? 'Another'} account{#if nextReplyChanged}{' · '}{/if}{/if}{#if nextReplyChanged}{selectedModelName(
                  selectedSettings.model,
                  availableModels,
                )} · {effortName(selectedSettings)}{#if !!observedReply?.settings?.fastMode !== !!selectedSettings.fastMode}{' · '}{fastModeName(
                    selectedSettings,
                  )}{/if}{/if}
            </p>
          {/if}
          <div
            class="chat-scroll"
            bind:this={chatScroll}
            onscroll={scrolled}
          >
            <div
              class="message-column"
              class:empty={!active?.messages.length}
              bind:this={chatColumn}
            >
              {#if active?.messages.length}
                {#each active.messages as m, i (m.id)}{@const day = dayStarts.get(m.id)}{#if day}<div
                      class="message-day"
                      role="separator"
                      aria-label={day.name}
                    >
                      <span title={day.date}>{day.name}</span>
                    </div>{/if}<MessageView
                    message={m}
                    startedBy={active.startedBy?.chatId}
                    awaitsWork={awaitsWork(m)}
                    questionDrafts={m.runId ? questionDrafts[m.runId] : undefined}
                    idle={waitsForWork(m)}
                    onHold={m.status === 'running' ? activeHold : undefined}
                    underWay={m.status === 'running' ? activeWork : undefined}
                    {holdChats}
                    background={messageBackgroundWork(m, hostBackground[active.id], {
                      earlier: carriedWork?.earlier.get(m.id),
                      carried: carriedWork?.carried.has(m.id),
                      latest: m.id === activeLatestReply,
                    })}
                    {chatChanges}
                    folder={active.location?.path}
                    timeTotal={timeTotals.get(m.id)}
                    limitUse={m.role === 'assistant'
                      ? limitUse.byRun.get(m.runId ?? m.id)
                      : undefined}
                    earlierUsage={earlierUsages?.get(m.id)}
                    ownCost={replyCosts?.get(m.id)}
                    openTimeReport={m.role === 'assistant' && m.status !== 'running'
                      ? () => active && (timeReportOpen = { chat: active.id, reply: m.id })
                      : undefined}
                    switchNotice={switchNotices.get(m.id)}
                    switchColor={connectionColor(accountSwitches.get(m.id))}
                    agent={active.settings}
                    canRetry={!readOnlyChat &&
                      i === active.messages.length - 1 &&
                      (m.status === 'error' || m.status === 'cancelled') &&
                      !m.cutOff &&
                      !active.messages[i - 1]?.fromChat &&
                      !active.messages[i - 1]?.fromWork &&
                      !activeRunning}
                    retry={() => void send(true)}
                    retryDisabled={!canSend}
                    switchAccount={!readOnlyChat &&
                    i === active.messages.length - 1 &&
                    switchableConnections.length &&
                    !activeRunning
                      ? () => agentPicker?.showPicker()
                      : undefined}
                    continuation={i === active.messages.length - 1
                      ? continuationOf(active, m)
                      : undefined}
                    cutOff={m.cutOff ? cutOffOf(active, i) : undefined}
                    rewind={m.role === 'user' &&
                    !m.fromChat &&
                    !m.fromWork &&
                    !m.senders &&
                    !readOnlyChat
                      ? () => openRewind(m.id)
                      : undefined}
                    undoEdits={!readOnlyChat && m.runId && m.fileChanges?.edits.length
                      ? () => openUndoFiles(m.runId)
                      : undefined}
                    historyDisabled={activeRunning || historyBusy || !!activeWaiting.length}
                    fork={!readOnlyChat && m.role === 'assistant' && m.status !== 'running'
                      ? () => active && void forkChat(active.id, m.id)
                      : undefined}
                    forkDisabled={forking || imagesLoading}
                    {openArtifact}
                    inherited={carriedWork?.inherited.get(m.id)}
                    carried={!!carriedWork?.carried.has(m.id)}
                    openSubagent={(agentId, messageId = m.id) => openSubagent(messageId, agentId)}
                    openedSubagent={subagentShown ? subagentView : undefined}
                    openScreen={(card) => openScreen(card.environmentId, card.id)}
                    openPage={claudePagesInApp()
                      ? (card) =>
                          active &&
                          openPage(active.id, card, (m.settings ?? active.settings).connectionId)
                      : undefined}
                    startedChats={m.status === 'running' && m.runId
                      ? startedCards.get(m.runId)
                      : undefined}
                    implementPlan={!readOnlyChat &&
                    !activeRunning &&
                    implementablePlan(active, m) &&
                    canSendQueued(active)
                      ? () => active && implementPlan(active)
                      : undefined}
                  />{/each}
                {#if jumpShown}<div class="jump-to-end-rail">
                    <button
                      type="button"
                      class="jump-to-end"
                      class:live={activeRunning}
                      title="Jump to latest"
                      aria-label="Jump to latest"
                      onclick={jumpToEnd}><ArrowDown size={16} /></button
                    >
                  </div>{/if}
              {:else}<div class="chat-empty">
                  {#if selectedAccount}<div class="welcome-account">
                      <AccountMark
                        glyph={selectedAccount.mark}
                        color={selectedAccount.color}
                        size="large"
                      />
                    </div>{:else}<span
                      class="large-provider"
                      style:--provider-color={providers[selectedAgent.provider].color}
                      >{providers[selectedAgent.provider].mark}</span
                    >{/if}<span class="eyebrow"
                    >A conversation with {selectedAccount?.name ?? selectedAgent.name}</span
                  >
                  <h1>
                    {currentScratch?.workflow
                      ? currentScratch.workflow.id
                        ? 'What should change?'
                        : currentScratch.workflow.mode === 'mission'
                          ? 'What’s the goal?'
                          : 'What should it do?'
                      : 'What’s on your mind?'}
                  </h1>
                  {#if currentScratch?.workflow && !currentScratch.workflow.id}{@const mode =
                      currentScratch.workflow.mode}<div
                      class="workflow-kind"
                      role="radiogroup"
                      aria-label="Create"
                      tabindex="-1"
                      onkeydown={(event) => workflowKindKey(event, mode)}
                    >
                      <button
                        type="button"
                        role="radio"
                        data-kind="workflow"
                        aria-checked={mode === 'workflow'}
                        tabindex={mode === 'workflow' ? 0 : -1}
                        onclick={() => setWorkflowMode('workflow')}
                        ><Workflow size={15} aria-hidden="true" />Static</button
                      ><button
                        type="button"
                        role="radio"
                        data-kind="mission"
                        aria-checked={mode === 'mission'}
                        tabindex={mode === 'mission' ? 0 : -1}
                        onclick={() => setWorkflowMode('mission')}
                        ><Target size={15} aria-hidden="true" />Dynamic</button
                      >
                    </div>{#if mode === 'workflow'}<div
                        class="workflow-presets"
                        role="group"
                        aria-label="Start from"
                      >
                        {#each presets as preset (preset.id)}<button
                            type="button"
                            onclick={() => void startPreset(preset.id)}
                            ><GitPullRequest size={14} aria-hidden="true" />{preset.name}</button
                          >{/each}
                      </div>{/if}{/if}
                </div>{/if}
            </div>
            <div class="chat-virtual-space" aria-hidden="true" bind:this={chatSpace}></div>
          </div>
          <div
            class="composer-area"
            class:at-rest={composerAtRest}
            bind:this={composerArea}
            onfocusin={(event) => {
              // Only the field opens it: a tap on the button or a bar beside it must land there,
              // not on what the opening composer moves under the finger.
              if (event.target === composerInput) composerOpen = true;
            }}
          >
            {#if readOnlyChat}<div class="workflow-owned" role="note">
                {#if workflowHome}<button
                    class="text-button back"
                    onclick={() => workflowHome && openWorkflowChat(workflowHome.id)}
                    ><ArrowLeft size={14} aria-hidden="true" />{workflows.summaries.get(
                      chatWorkflow ?? '',
                    )?.kind === 'definition'
                      ? 'Assistant'
                      : 'Orchestrator'}</button
                  >{:else if activeWorkflow?.mode === 'dynamic'}<Target
                    size={15}
                    aria-hidden="true"
                  />{:else}<Workflow size={15} aria-hidden="true" />{/if}<span
                  >Part of <strong>{activeWorkflow?.title ?? 'a workflow'}</strong></span
                >
              </div>
            {:else}{#if active?.rewind}<div class="setup-hint neutral" role="status">
                <Rewind size={15} aria-hidden="true" /><span
                  >Conversation rewound; files unchanged.</span
                ><button
                  class="text-button"
                  disabled={historyBusy || activeRunning}
                  onclick={() => void changeHistory().catch((e) => (historyError = String(e)))}
                  >Undo rewind</button
                >
              </div>{/if}
            {#if historyError}<p class="attachment-notice" role="alert">{historyError}</p>{/if}
            {#if selectedComputerOffline}<div class="setup-hint">
                <Laptop size={15} />{selectedComputer?.name} is offline.
              </div>
            {:else if locationPending || (!selectedLocation && !active)}<div class="setup-hint">
                <Laptop size={15} />{selectedComputer
                  ? 'This computer has no available execution environment.'
                  : 'Choose a computer.'}
              </div>
            {:else if !active && !selectedSettings.connectionId && selectedComputer?.wsl && desktop()}<div
                class="setup-hint"
              >
                <Plug size={15} />{providers[selectedAgent.provider].name} needs to be set up.<button
                  class="text-button"
                  onclick={() => openConnections()}
                  >Open Connections<ArrowRight size={13} /></button
                >
              </div>
            {:else if !selectedStatus && desktop()}<div class="setup-hint">
                {#if selectedRemote}<Laptop size={15} />Computer offline or relay disconnected.
                {:else if selectedSettings.connectionId && !selectedConnection}<Plug
                    size={15}
                  />This connection is no longer available.
                {:else}<Spinner icon={RefreshCw} size={15} />Checking this computer’s CLIs…{/if}
              </div>
            {:else if !selectedStatus?.installed && !selectedCheckFailed && desktop()}<div
                class="setup-hint"
              >
                <Plug size={15} />{providers[selectedAgent.provider].name} needs to be set up.<button
                  class="text-button"
                  onclick={() => openConnections(selectedSettings.connectionId)}
                  >Open Connections<ArrowRight size={13} /></button
                >
              </div>
            {:else if selectedStatus && (selectedStatus.installed || selectedCheckFailed) && selectedStatus.auth !== 'ready'}<div
                class="setup-hint"
                role="status"
              >
                <Plug size={15} />
                {#if selectedStatus.auth === 'login'}Sign in to {agentOptions.find(
                    (option) => option.id === selectedAgentOption,
                  )?.name ?? providers[selectedAgent.provider].name}.
                {:else}We couldn't verify your {providers[selectedAgent.provider].name} connection.{/if}
                <button
                  class="text-button"
                  onclick={() => openConnections(selectedSettings.connectionId)}
                  >Open Connections<ArrowRight size={13} /></button
                >
              </div>{/if}
            <form
              class="composer"
              aria-label="Message composer"
              onsubmit={(e) => {
                e.preventDefault();
                void send();
              }}
            >
              {#if activeGoal && active}{@const chat = active}<GoalBar
                  goal={activeGoal}
                  idle={!readOnlyChat && !activeRunning && canSendQueued(chat)}
                  resume={() => actOnGoal(chat, 'resume')}
                  clear={() => actOnGoal(chat, 'clear')}
                />{/if}
              {#if activeQueue.length}<ul
                  class="queued-messages"
                  role="list"
                  aria-label="Queued messages"
                >
                  {#each activeQueue as item (item.id)}<li class="queued-message" role="listitem">
                      <span class="queued-badge" class:held={item.held}
                        >{activeId && takingOver[activeId] === item.id
                          ? 'Sending now'
                          : item.held
                            ? 'Not sent'
                            : activeRunning
                              ? 'After this reply'
                              : 'Queued'}</span
                      >
                      <span class="queued-text" title={item.text}>{queuedPreview(item)}</span>
                      <button
                        type="button"
                        class="queued-remove"
                        aria-label="Return queued message to the composer"
                        title="Return to the composer"
                        disabled={!!takingBack[item.id]}
                        onclick={() => {
                          if (activeId) void takeBackQueued(activeId, [item]);
                        }}><X size={13} /></button
                      >
                    </li>{/each}
                </ul>{/if}
              {#if compareDraft}{@const draft = compareDraft}<CompareRuns
                  choices={draft.choices.map((choice) => ({
                    id: choice.id,
                    count: choice.count,
                    ...runLabel(choice.settings),
                  }))}
                  next={runLabel(selectedSettings)}
                  oneAtATime={draft.oneAtATime}
                  disabled={comparing}
                  add={addCompareChoice}
                  count={setCompareCount}
                  sequence={(value) => (draft.oneAtATime = value)}
                />{/if}
              {#if attachedImages.length}<ImageAttachments
                  images={attachedImages}
                  remove={(id) => {
                    attachedImages = attachedImages.filter((image) => image.id !== id);
                    attachmentError = '';
                  }}
                />{/if}
              <input
                bind:this={imageInput}
                type="file"
                accept={imageTypes.join(',')}
                multiple
                hidden
                aria-label="Image files"
                onchange={(event) => {
                  const files = Array.from(event.currentTarget.files ?? []);
                  event.currentTarget.value = '';
                  void attachImages(files);
                }}
              />
              <textarea
                bind:this={composerInput}
                aria-label="Message"
                placeholder={compareDraft
                  ? 'Describe the task…'
                  : activeRunning && !waitingReply
                  ? persistentReply
                    ? observedReply && restsNow(observedReply)
                      ? `Message ${selectedAgent.name} to wake it…`
                      : `Message ${selectedAgent.name}…`
                    : `Message ${selectedAgent.name} after this reply…`
                  : currentScratch?.workflow && !currentScratch.workflow.id
                    ? currentScratch.workflow.mode === 'mission'
                      ? 'Describe the goal…'
                      : 'Describe the workflow…'
                    : `Message ${selectedAgent.name}…`}
                bind:value={prompt}
                readonly={!!startingHere}
                rows="3"
                onmousedown={(event) => {
                  // The tap opens it (`openComposer`) instead of placing the caret.
                  if (composerAtRest) event.preventDefault();
                }}
                onclick={() => {
                  if (composerAtRest) openComposer();
                }}
                onpaste={(event) => {
                  const files = Array.from(event.clipboardData?.files ?? []);
                  if (files.length) {
                    event.preventDefault();
                    void attachImages(files);
                  }
                }}
                onkeydown={(e) => {
                  if (composerCommands?.keydown(e)) return;
                  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && !mobile) {
                    e.preventDefault();
                    void send();
                  }
                }}></textarea>
              <ComposerCommands
                conversationId={active?.id}
                forked={active?.forked}
                bind:this={composerCommands}
                bind:references={draftMentions}
                bind:staleTokens={staleMentionTokens}
                bind:referenceSelection={mentionSelection}
                input={composerInput}
                bind:prompt
                settings={selectedSettings}
                persistent={persistentOffered}
                location={selectedLocation?.path ? selectedLocation : undefined}
                available={selectedConnectionAvailable &&
                  !!selectedStatus?.installed &&
                  selectedStatus.auth === 'ready'}
                busy={activeRunning}
                scope={activeId ?? draftKey.scratch(scratchId)}
                oncommand={(name) => {
                  if (name === 'model' || name === 'reasoning') {
                    // Their pickers are among what a phone's resting composer hides.
                    composerOpen = true;
                    const picker = () => (name === 'model' ? modelPicker : reasoningPicker);
                    void tick().then(() => picker()?.showPicker());
                  } else if (name === 'instructions') editorOpen = true;
                  else if (name === 'fast' || name.startsWith('fast:')) commandFastMode(name);
                  else if (name === 'persistent') commandPersistent();
                  else if (name === 'context') contextOpen = true;
                  else if (name === 'time') {
                    if (active) timeReportOpen = { chat: active.id };
                  }
                  else if (name === 'usage') usageExpanded = true;
                  else if (name === 'costs') view = 'costs';
                  else if (name === 'rewind') openRewind();
                  else if (name === 'undo') openUndoFiles();
                  else if (name === 'connections') view = 'connections';
                  else if (name === 'screens') {
                    conversationScope = 'screens';
                    if (mobile) void toggleSidebar(true);
                  } else if (name === 'settings') view = 'settings';
                  else if (name === 'import') openImport();
                  else if (name === 'reservations') openReservations();
                  else if (name === 'new') {
                    const remaining = composerContent(),
                      from = composerDraftKey;
                    newChat(
                      selectedSettings.provider,
                      selectedSettings.connectionId,
                      selectedFolder,
                      selectedComputerId,
                      true,
                      false,
                    );
                    // The rest of the command moves into the new conversation's draft.
                    if (composerDraftKey !== from) carryDraft(from, remaining);
                  }
                }}
              />
              {#if imagesLoading}<p class="attachment-notice" role="status">Reading images…</p>{/if}
              {#if comparing}<p class="attachment-notice" role="status">Preparing the runs…</p>{/if}
              {#if startingHere}<p class="attachment-notice" role="status">
                  {startingHere.status}{#if startingHere.apart}<button
                      type="button"
                      class="text-button"
                      onclick={() => delete starting[scratchId]}>Cancel</button
                    >{/if}
                </p>{/if}
              {#if imagesSending}<p class="attachment-notice" role="status">{desktop() ? 'Saving images…' : 'Uploading images…'}</p>{/if}
              {#if attachmentError}<p class="attachment-notice" role="alert">{attachmentError}</p>
              {:else if attachedImages.length && !imagesSupported}<p
                  class="attachment-notice"
                  role="alert"
                >
                  Images are unavailable for this agent.
                </p>{/if}
              <div class="composer-bottom" class:larger-text={appearance.textScale > 1.1}>
                <div class="composer-tools">
                  {#if currentScratch?.workflow && !currentScratch.workflow.id}
                    {#if currentScratch.workflow.mode === 'mission'}<DriverPicker
                        compact
                        drivers={workflowPickers.drivers}
                        value={missionDriver ?? {
                          preferred: workflowPickers.defaultDriver,
                          elsewhere: true,
                        }}
                        onchange={(next) => (missionDriver = next)}
                      />{/if}
                  {:else}<PlanModePicker settings={selectedSettings} disabled={!loaded || activeRunning} iconOnly={mobile} change={changeSettings} />{/if}
                  {#if fastOffered}<button
                      type="button"
                      class="fast-toggle"
                      class:blocked={!!fastModeBlock(currentModel)}
                      aria-label="Fast mode"
                      aria-pressed={!!selectedSettings.fastMode}
                      title={fastModeTitle(currentModel)}
                      disabled={!loaded}
                      onclick={() =>
                        changeSettings({ ...selectedSettings, fastMode: !selectedSettings.fastMode })}
                      ><Zap size={16} aria-hidden="true" /></button
                    >{/if}
                  {#if !active && !currentScratch?.workflow}<button
                      type="button"
                      class="fast-toggle compare-toggle"
                      aria-label="Compare"
                      aria-pressed={!!compareDraft}
                      title="Compare"
                      disabled={!loaded || comparing || !!startingHere}
                      onclick={toggleCompare}
                      ><Columns3 size={16} aria-hidden="true" /></button
                    >{/if}
                  <button
                    type="button"
                    class="attach-button"
                    aria-label="Attach images"
                    title={imagesSupported ? 'Attach images' : 'Images are unavailable for this agent'}
                    disabled={!imagesSupported || !!startingHere}
                    onclick={() => imageInput?.click()}><Paperclip size={17} /></button
                  >
                  <button
                    type="button"
                    class="template-button"
                    aria-label="Templates"
                    title="Templates"
                    disabled={!loaded || !!startingHere}
                    onclick={() => (templatesOpen = true)}><FileText size={16} /></button
                  >
                  <!-- Where a new chat starts, or the worktree a chat works in, is the last tool. -->
                  {#if startRepository}<ChatStart
                      repository={startRepository}
                      branch={startingBranch(startRepository, startBranch)}
                      worktree={startApart}
                      disabled={!loaded || selectingLocation || !!startingHere}
                      bind:open={branchPickerOpen}
                      onbranch={chooseBranch}
                      onworktree={chooseWorktree}
                    />{:else if active?.worktree}{@const worktree = active.worktree}<span
                      class="composer-worktree"
                      role="img"
                      aria-label={`Worktree · ${worktree.branch}`}
                      title={`Worktree · ${worktree.branch}\n${active.location?.path ?? ''}`}
                      ><FolderGit2 size={16} aria-hidden="true" /></span
                    >{/if}
                </div>
                <!-- What is sent to a reply in Persistent mode reaches it without a button of its own. -->
                {#if activeRunning && steeringSupported && !persistentReply}<div class="composer-steer">
                    <button
                      type="button"
                      class="steer-button"
                      style:--word={`${steerWord}px`}
                      disabled={!canSteer}
                      onclick={() => void steer()}
                      aria-label={activeSteering ? 'Sending…' : undefined}
                      title={activeSteering
                        ? 'Sending…'
                        : !steerHeld
                          ? 'Send to the running reply'
                          : steerCarries
                            ? 'Commands wait for the next reply'
                            : 'Images, mentions and commands wait for the next reply'}
                      ><span class="steer-face"
                        ><span
                          >{#if activeSteering}<Spinner size={16} />{:else}<ShipWheel
                              size={16}
                              aria-hidden="true"
                            />{/if}</span
                        ><span bind:clientWidth={steerWord}>Steer</span></span
                      ></button
                    >
                  </div>{/if}
                <!-- The model and reasoning the message goes to stay beside the button that sends
                     it, and wrap with it on narrow composers. -->
                <div class="composer-send">
                  {@render modelChoice(mobile)}{@render reasoningChoice(mobile)}{#if sendStops}<button
                      class="send-button stop-button"
                      type="button"
                      onclick={stop}
                      disabled={activeStopping || !stopReady}
                      aria-label={activeStopping ? 'Stopping…' : 'Stop response'}
                      title={activeStopping ? 'Stopping…' : 'Stop response'}
                      >{#if activeStopping}<Spinner size={17} />{:else}<CircleStop
                          size={19}
                        />{/if}</button
                    >{:else if activeRunning}<button
                      class="send-button"
                      type="submit"
                      disabled={!canQueue || (!prompt.trim() && !attachedImages.length)}
                      aria-label={waitingReply || (persistentReply && steerReady)
                        ? 'Send message'
                        : 'Queue message'}
                      title={waitingReply
                        ? 'Send now'
                        : persistentReply && steerReady
                          ? 'Send to the running reply'
                          : 'Send after this reply'}
                      ><ArrowUp size={19} /></button
                    >{:else}<button
                      class="send-button"
                      type="submit"
                      onclick={sendOnce}
                      disabled={!canSend || comparing || (!prompt.trim() && !attachedImages.length)}
                      aria-label="Send message"><ArrowUp size={19} /></button
                    >{/if}
                </div>
              </div>
            </form>
            <UsagePanel
              {canCompact}
              compact={() => void send(false, '/compact')}
              changeAutoCompact={(autoCompactTokens) => changeSettings({ ...selectedSettings, autoCompactTokens })}
              compactionSettingsDisabled={activeRunning}
              idleCompactTokens={active && compactsWhenIdle(active)
                ? workspace.preferences.idleCompactTokens
                : undefined}
              ownTurns={active ? ownTurns[active.id] : undefined}
              bind:expanded={usageExpanded}
              conversation={active}
              settings={selectedSettings}
              model={currentModel}
              snapshot={selectedUsage}
              chatLimitUse={active ? limitUse.byChat.get(active.id) : undefined}
              limitAccount={selectedLimitAccount}
              loading={selectedUsageChecking}
              renewing={selectedUsageRenewing}
              error={usageErrors[selectedUsageKey] ?? ''}
              preview={!desktop() && !paired}
              accountName={workspace.fleet.accounts.find(a => a.id === workspace.fleet.connections.find(c => c.id === selectedSettings.connectionId)?.accountId)?.name}
              accountUnavailable={!canQueryConnection(selectedSettings.connectionId, selectedSettings.provider)}
            />{/if}
          </div>
        </section>{/if}
        <!-- The gap between a workflow's chat card and its graph resizes the card. -->
        {#if graphFirst && workflowChatShown && viewportWidth > 760}<PanelResize
            gutter={16}
            side="right"
            availableWidth={chatWorkspaceWidth}
            share={0.36}
            onresize={(width) => (chatCardWidth = width)}
            storageKey="agent-studio.workflow-chat-share"
            label="Resize chat"
            controls="chat-area"
          />{/if}
        {#if shownArtifact && panelChat}{@const chat = panelChat}{#if 'page' in shownArtifact}{@const shown = shownArtifact}{#key `${chat}:${shown.page.id}`}<ClaudePageViewer
                view={shown}
                accountName={workspace.fleet.accounts.find((a) => a.id === shown.account)?.name}
                accountColor={accountColorValue(colorsByAccount.get(shown.account)?.color)}
                takeFocus={shown.focus}
                changeMode={(mode) => showArtifactAs(chat, mode)}
                reload={() => (shown.load = crypto.randomUUID())}
                close={() => closeArtifact(chat)}
              />{/key}{:else}{#key `${chat}:${shownArtifact.artifact.id}`}<ArtifactViewer
              artifact={shownArtifact.artifact}
              mode={shownArtifact.mode}
              takeFocus={shownArtifact.focus}
              beside={shownArtifact.beside}
              changeMode={(mode) => showArtifactAs(chat, mode)}
              close={() => closeArtifact(chat)}
            />{/key}{/if}{/if}
        {#if graphFirst && chatWorkflow}{@const workflowId = chatWorkflow}{#await workflowView() then { default: WorkflowView }}{#key `${workspaceSession}/${workflowId}`}<div
                class="workflow-main"
              >
                <WorkflowView
                  client={workflows}
                  id={workflowId}
                  pickers={workflowPickers}
                  conversation={(id) => workspace.conversations.find((c) => c.id === id)}
                  openChat={openWorkflowChat}
                  openDoc={openWorkflow}
                  deleteChats={deleteWorkflowChats}
                  closed={() => newChat()}
                  chat={workflowHasChat(workflowId) ? () => toggleWorkflowChat(workflowId) : undefined}
                  chatShown={workflowChatShown}
                  bind:run={panelRuns[workflowId]}
                  {webhookUrl}
                />
              </div>{/key}{/await}{:else if workflowDraft && currentScratch?.workflow}{@const mode =
            currentScratch.workflow.mode}{#await workflowDraftView() then { default: WorkflowDraft }}<div
              class="workflow-main"
            >
              <WorkflowDraft {mode} orchestrator={draftOrchestrator} />
            </div>{/await}{/if}
        {#if subagentShown && subagentReply && subagentView && panelChat}{@const chat = panelChat}{#key chat}<SubagentPanel
              message={subagentReply}
              agentId={subagentView.agentId}
              takeFocus={subagentView.focus}
              folder={active?.location?.path}
              connectionId={(subagentReply.settings ?? active?.settings)?.connectionId}
              carried={!!carriedWork?.carried.has(subagentReply.id)}
              open={(agentId) => subagentReply && openSubagent(subagentReply.id, agentId)}
              close={() => closeSubagent(chat)}
            />{/key}{/if}
        <FileViewer viewer={shownFiles} chat={activeId} />
      </div>
    {:else if view === 'connections'}
      <div class="page-card">
      {#key workspaceSession}
        <FleetManager
          bind:workspace
          {installation}
          {wslDiscovery}
          {wslError}
          {cliInventories}
          {cliUpdates}
          {usageSnapshots}
          {usageLoading}
          {usageErrors}
          bind:statuses={connectionStatuses}
          {presence}
          reconnecting={relayRestorePending && !!syncError}
          {syncStatus}
          {syncError}
          {syncNotice}
          {paired}
          save={persist}
          refresh={() => refresh(true)}
          connect={pair}
          disconnect={unpair}
          resolveConflict={async () => {
            const backup = await resolveRelaySettings();
            notice = `Local workspace backed up to ${backup}. Using the relay’s computer and account settings.`;
            await syncNow();
          }}
          chat={(provider, connectionId, computerId) =>
            newChat(provider, connectionId, undefined, computerId)}
          providerStatuses={statuses}
          {login}
          {signIns}
          cancelSignIn={stopSignIn}
          {sendSignInCode}
          running={localRunning}
          highlight={connectionsHighlight}
          {usedTogether}
          usageRenewing={(provider, connectionId) =>
            usageRenewing({ provider, model: '', connectionId })}
        />
      {/key}
      </div>
    {:else if view === 'settings'}
      <div class="page-card">
      {#key workspaceSession}
        <SettingsPage
          {paired}
          {workspaceSession}
          {exportWorkspace}
          {appUpdate}
          {restartToUpdate}
          {cliUpdates}
          {applyCliUpdates}
          environmentName={(id) =>
            workspace.fleet.environments.find((environment) => environment.id === id)?.name ??
            'This computer'}
          balanceAccounts={!!workspace.preferences.balanceAccounts}
          {setBalanceAccounts}
          {balanceChoices}
          {setBalanceIncluded}
          claudeInstructions={workspace.claudeInstructions}
          {saveClaudeInstructions}
          codexInstructions={workspace.codexInstructions}
          {saveCodexInstructions}
          autoCompactDefaults={workspace.autoCompactDefaults}
          {saveAutoCompactDefault}
          idleCompactTokens={workspace.preferences.idleCompactTokens}
          {setIdleCompactTokens}
          importChats={desktop() ? openImport : undefined}
          {worktreesMoved}
        />
      {/key}
      </div>
    {:else if view === 'costs'}
      <div class="page-card">
      {#key workspaceSession}
        {#if limitUseRead}<CostReport
            source={limitUseRead}
            fleet={workspace.fleet}
            colors={colorsByAccount}
            bind:choices={costsShown}
          />{/if}
      {/key}
      </div>
    {:else if view === 'screen' && openedScreen}
      <!-- The screen shows below, among the screens this window keeps open. -->
    {:else if view === 'workflow' && openedWorkflow}
      {#await workflowView() then { default: WorkflowView }}
        {#key `${workspaceSession}/${openedWorkflow}`}
          <WorkflowView
            client={workflows}
            id={openedWorkflow}
            pickers={workflowPickers}
            conversation={(id) => workspace.conversations.find((c) => c.id === id)}
            openChat={openWorkflowChat}
            openDoc={openWorkflow}
            deleteChats={deleteWorkflowChats}
            closed={() => {
              openedWorkflow = undefined;
              newChat();
            }}
            bind:run={openedWorkflowRun}
            chat={(() => {
              const shown = openedWorkflow ? workflows.summaries.get(openedWorkflow) : undefined;
              return shown && (shown.kind === 'definition' || shown.mode === 'dynamic')
                ? () => openWorkflow(shown.id)
                : undefined;
            })()}
            {webhookUrl}
          />
        {/key}
      {:catch error}
        <p class="error-banner" role="alert">{String(error).replace(/^Error: /, '')}</p>
      {/await}
    {/if}
    {#each keptScreens as kept (kept.key)}
      {@const shown = view === 'screen' && openedScreen?.id === kept.id}
      {@const summary = screenSummary(kept.id)}
      {@const environment = workspace.fleet.environments.find((e) => e.id === kept.environmentId)}
      {@const creator = workspace.conversations.find((c) => c.id === summary?.conversationId)}
      <div class="screen-kept" hidden={!shown}>
        <ScreenView
          environmentId={kept.environmentId}
          id={kept.id}
          {summary}
          {shown}
          shell={screenShell(kept.environmentId)}
          computerName={(environment &&
            computers.find((c) => c.id === computerViewId(environment))?.name) ??
            'Its computer'}
          online={environmentOnline(kept.environmentId)}
          openConversation={creator ? () => openConversation(creator) : undefined}
          chat={chatFromScreen}
          changed={noteScreen}
          runningChanged={(count) => {
            const listed = screenSummary(kept.id);
            if (listed && (listed.running ?? 0) !== count) listed.running = count;
          }}
          deleted={screenDeleted}
        />
      </div>
    {/each}
  </main>
</div>
{#if folderBrowserOpen && !active}
  <FolderBrowser
    computerId={selectedComputer?.computerId ?? selectedComputerId}
    computerName={selectedComputer?.name ?? 'Computer'}
    environments={computerEnvironments}
    executionEnvironmentId={selectedExecutionEnvironment?.id}
    initialEnvironment={selectedLocation?.environmentId ?? selectedConnection?.environmentId}
    initialLocation={selectedLocation}
    recent={savedLocations}
    browse={listFolders}
    choose={(location) => chooseLocation(location, true)}
    close={() => (folderBrowserOpen = false)}
  />
{/if}
{#if timeReportOpen && active?.id === timeReportOpen.chat}<TimeReportDialog
    messages={active.messages}
    title={active.title}
    folder={active.location?.path}
    initial={timeReportOpen.reply}
    close={() => (timeReportOpen = null)}
  />{/if}
{#if resourcesOpen}<ResourcesDialog
    {resources}
    title={pcChatTitle}
    open={(id) => {
      const conversation = workspace.conversations.find((c) => c.id === id);
      resourcesOpen = false;
      if (conversation) openConversation(conversation);
    }}
    close={() => (resourcesOpen = false)}
  />{/if}
{#if reservationsOpen}<ReservationsDialog
    reservations={pcReservations}
    turns={pcTurns}
    slots={pcSlots}
    trains={pcTrains}
    waiting={pcWaiting}
    waits={pcWaits}
    works={pcTasks}
    builds={pcBuilds}
    title={pcChatTitle}
    opens={(id) => workspace.conversations.some((c) => c.id === id)}
    open={(id) => {
      const conversation = workspace.conversations.find((c) => c.id === id);
      reservationsOpen = false;
      if (conversation) openConversation(conversation);
    }}
    close={() => (reservationsOpen = false)}
  />{/if}
{#if contextOpen}<ModelContext
    running={activeRunning}
    conversationId={active?.id}
    forked={active?.forked}
    settings={selectedSettings}
    location={selectedLocation?.path ? selectedLocation : undefined}
    modelName={selectedModelName(selectedSettings.model, availableModels)}
    accountName={workspace.fleet.accounts.find((a) => a.id === selectedConnection?.accountId)
      ?.name ?? 'Existing CLI login'}
    computerName={selectedComputer?.name ?? 'This computer'}
    close={() => (contextOpen = false)}
    inspected={noteInstructions}
    {contextWindow}
    useSkill={(name, path) => {
      prompt = `Use the skill ${JSON.stringify(name)} at ${JSON.stringify(path)} for this request.\n\n${prompt}`;
      contextOpen = false;
      timeReportOpen = null;
      void tick().then(() =>
        document.querySelector<HTMLTextAreaElement>('[aria-label="Message"]')?.focus(),
      );
    }}
  />{/if}
{#if editorOpen}<ChatInstructions
    instructions={selectedSettings.instructions}
    outputSchema={selectedSettings.outputSchema}
    maxThinkingTokens={selectedSettings.maxThinkingTokens}
    fallbackModel={selectedSettings.fallbackModel}
    provider={selectedSettings.provider}
    close={() => (editorOpen = false)}
    save={(instructions, outputSchema, maxThinkingTokens, fallbackModel) => {
      changeSettings({
        ...selectedSettings, instructions, outputSchema, maxThinkingTokens, fallbackModel,
      });
      editorOpen = false;
    }}
  />{/if}
{#if templatesOpen && view === 'chat'}
  <InputTemplates
    templates={workspace.inputTemplates ?? []}
    draft={prompt}
    close={closeTemplates}
    save={(template, previous) => updateInputTemplate(template, previous)}
    remove={(template) => updateInputTemplate(undefined, template)}
    insert={(text) => {
      prompt = appendTemplateInput(prompt, text);
      closeTemplates();
      void tick().then(() => composerInput?.setSelectionRange(prompt.length, prompt.length));
    }}
  />
{/if}
{#if conversationMenu && menuConversation}
  {#key conversationMenu}
    <ConversationContextMenu
      x={conversationMenu.x}
      y={conversationMenu.y}
      name={menuConversation.title}
      trigger={conversationMenu.trigger}
      close={closeConversationMenu}
      remove={requestConversationDeletion}
      fork={() => menuConversation && void forkChat(menuConversation.id)}
      forkDisabled={forking || imagesLoading || forkPoint(menuConversation) < 0}
      snooze={snoozeFromMenu}
      snoozed={!!snoozeOf(menuConversation)}
      snoozeDisabled={conversationRunning(menuConversation)}
      pin={pinFromMenu}
      pinned={pinsByChat.has(menuConversation.id)}
      removeWorktree={menuConversation.worktree?.id &&
      menuConversation.location &&
      readsRepositories(menuConversation.location.environmentId)
        ? () => {
            worktreeDialog = menuConversation.id;
            closeConversationMenu();
          }
        : undefined}
      removeWorktreeDisabled={!!menuConversation.worktree?.id &&
        worktreeChats(menuConversation.worktree.id).some(conversationRunning)}
      {...menuMoves(conversationMenu.order, () => closeConversationMenu())}
    />
  {/key}
{:else if conversationMenu && menuScratch}
  {#key conversationMenu}
    <ConversationContextMenu
      x={conversationMenu.x}
      y={conversationMenu.y}
      name={`Unsent draft: ${menuScratch.title}`}
      trigger={conversationMenu.trigger}
      close={closeConversationMenu}
      remove={requestScratchDiscard}
      removeLabel="Discard draft"
    />
  {/key}
{/if}
{#if headingMenu}
  {#key headingMenu}
    <ConversationContextMenu
      x={headingMenu.x}
      y={headingMenu.y}
      name={headingMenu.name}
      trigger={headingMenu.trigger}
      close={closeHeadingMenu}
      {...menuMoves(headingMenu.order, () => closeHeadingMenu())}
    />
  {/key}
{/if}
{#if importOpen}
  {#key workspaceSession}
    <ImportChats
      fleet={workspace.fleet}
      close={() => (importOpen = false)}
      save={saveImported}
      open={openImported}
    />
  {/key}
{/if}
{#if switching}<SwitchBranchDialog {...switching} />{/if}
{#if worktreeDialog}{@const chat = workspace.conversations.find(
    (c) => c.id === worktreeDialog,
  )}{@const id = chat?.worktree?.id}{#if chat?.worktree && chat.location && id}<WorktreeDialog
      environmentId={chat.location.environmentId}
      {id}
      worktree={chat.worktree}
      path={chat.location.path}
      close={() => (worktreeDialog = null)}
      prepare={() => releaseWorktree(id)}
    />{/if}{/if}
{#if comparisonDialog}{@const dialog = comparisonDialog}{@const comparison = workspace.comparisons?.find(
    (c) => c.id === dialog.id,
  )}{#if comparison}{@const picked = comparison.runs.find(
      (run) => run.conversationId === comparison.picked,
    )}<ComparisonDialog
      kind={dialog.kind}
      comparisonId={comparison.id}
      run={picked?.worktree ?? 0}
      folder={comparison.location?.path ? folderName(comparison.location.path) : 'the folder'}
      runs={comparison.runs.length}
      close={() => {
        if (comparisonDialog === dialog) comparisonDialog = null;
      }}
      prepare={() => releaseRuns(comparison)}
      done={() =>
        markComparison(
          comparison.id,
          dialog.kind === 'apply'
            ? { applied: new Date().toISOString() }
            : { removed: new Date().toISOString() },
        )}
    />{/if}{/if}
{#if historyAction && active?.id === historyAction.conversationId}
  {@const action = historyAction}
  {#key `${workspaceSession}:${active.id}:${historyAction.kind}:${historyAction.runId ?? ''}`}
    {#if historyAction.kind === 'rewind'}
      <RewindDialog
        conversation={active}
        close={() => {
          if (historyAction === action) historyAction = undefined;
        }}
        apply={(id) => changeHistory(id)}
      />
    {:else if historyAction.runId}
      {@const conversationId = active.id}
      {@const runId = historyAction.runId}
      <UndoFilesDialog
        {conversationId}
        {runId}
        connectionId={active.settings.connectionId}
        close={() => {
          if (historyAction === action) historyAction = undefined;
        }}
        prepare={() => prepareUndo(conversationId, action.session)}
        applied={(marks) => markFilesUndone(conversationId, marks, action.session)}
      />
    {/if}
  {/key}
{/if}
{#if deletion}<div class="modal-backdrop confirmation-backdrop" role="presentation">
    <div
      class="modal small-modal"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="delete-title"
      tabindex="-1"
      use:focusDeletionDialog
    >
      {#if deletion.type === 'draft'}<h2 id="delete-title">Discard draft?</h2>
        <p>“{deletion.name}” will be discarded. This cannot be undone.</p>
      {:else}<h2 id="delete-title">Delete {deletion.type}?</h2>
        <p>
          “{deletion.name}” will be removed from this workspace. This cannot be undone.
        </p>{/if}
      {#if deletingConversation}{@const along = deletedWith(deletingConversation)}{#if along.length}<p>
            {along.length === 1
              ? 'Its sub-chat goes with it.'
              : `Its ${along.length} sub-chats go with it.`}
          </p>{/if}{#if conversationRunning(deletingConversation)}<p>
            Its running reply will be stopped first.
          </p>{:else if along.some(conversationRunning)}<p>
            Running replies will be stopped first.
          </p>{/if}{/if}
      {#if deletionWork && deletionWork.chat === deletion.id && !deletionWork.unknown}{@const held =
          deletionWork.held}{@const lost = held && lostWork(held)}<p role="status">
          {#if !held}Checking its worktree…{:else}Its worktree will be removed{lost
              ? `, with ${lost}`
              : ''}.{held.kept ? ' Its branch is kept.' : ''}{/if}
        </p>{/if}
      {#if deletionError}<p role="alert">{deletionError}</p>{/if}
      <footer>
        <button class="secondary" disabled={deleting} onclick={() => (deletion = null)}
          >Cancel</button
        ><button
          class="danger"
          disabled={(deletion.type === 'conversation' && !deletingConversation) ||
            deleting ||
            (deletionWork?.chat === deletion.id && !deletionWork.held && !deletionWork.unknown)}
          onclick={remove}
          >{deleting
            ? 'Deleting…'
            : deletion.type === 'draft'
              ? 'Discard draft'
              : `Delete ${deletion.type}`}</button
        >
      </footer>
    </div>
  </div>{/if}
  {#if shutdown.state.phase === 'counting' || shutdown.state.phase === 'shutting'}<ShutdownCountdown
      watch={shutdown}
      onerror={(message) => (notice = message)}
    />{/if}
{/if}
